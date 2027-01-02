use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};

struct QueueInner<T> {
    items: VecDeque<T>,
    waker: Option<Waker>,
    sender_count: usize,
    closed: bool,
}

/// Zero-dependency async MPSC wake queue that wakes GPUI's foreground executor
/// directly via `Waker::wake()` with zero polling and zero idle CPU usage.
pub struct WakeSender<T> {
    inner: Arc<Mutex<QueueInner<T>>>,
}

impl<T> Clone for WakeSender<T> {
    fn clone(&self) -> Self {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        guard.sender_count = guard
            .sender_count
            .checked_add(1)
            .expect("WakeSender count overflow");
        drop(guard);
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> Drop for WakeSender<T> {
    fn drop(&mut self) {
        let waker = {
            let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            guard.sender_count = guard.sender_count.saturating_sub(1);
            if guard.sender_count == 0 {
                guard.closed = true;
                guard.waker.take()
            } else {
                None
            }
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T> WakeSender<T> {
    /// Enqueues `value` and returns `false` if the receiver has already been dropped.
    #[must_use]
    pub fn send(&self, value: T) -> bool {
        let waker = {
            let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.closed {
                return false;
            }
            guard.items.push_back(value);
            guard.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        true
    }
}

pub struct WakeReceiver<T> {
    inner: Arc<Mutex<QueueInner<T>>>,
}

impl<T> WakeReceiver<T> {
    pub fn recv(&mut self) -> RecvFuture<'_, T> {
        RecvFuture { inner: &self.inner }
    }
}

impl<T> Drop for WakeReceiver<T> {
    fn drop(&mut self) {
        let (items, waker) = {
            let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            guard.closed = true;
            (std::mem::take(&mut guard.items), guard.waker.take())
        };
        drop(items);
        drop(waker);
    }
}

pub struct RecvFuture<'a, T> {
    inner: &'a Arc<Mutex<QueueInner<T>>>,
}

impl<T> Drop for RecvFuture<'_, T> {
    fn drop(&mut self) {
        let waker = {
            let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            guard.waker.take()
        };
        drop(waker);
    }
}

impl<T> Future for RecvFuture<'_, T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(value) = guard.items.pop_front() {
            Poll::Ready(Some(value))
        } else if guard.closed {
            Poll::Ready(None)
        } else {
            let should_store = guard
                .waker
                .as_ref()
                .is_none_or(|existing| !existing.will_wake(cx.waker()));
            if should_store {
                guard.waker = Some(cx.waker().clone());
            }
            Poll::Pending
        }
    }
}

pub fn wake_channel<T>() -> (WakeSender<T>, WakeReceiver<T>) {
    let inner = Arc::new(Mutex::new(QueueInner {
        items: VecDeque::new(),
        waker: None,
        sender_count: 1,
        closed: false,
    }));
    (
        WakeSender {
            inner: inner.clone(),
        },
        WakeReceiver { inner },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Wake, Waker};

    struct CountingWake(AtomicUsize);

    impl Wake for CountingWake {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn recv_wakes_on_send_and_final_sender_drop_in_fifo_order() {
        let (tx1, mut rx) = wake_channel::<u32>();
        let tx2 = tx1.clone();
        let wakes = Arc::new(CountingWake(AtomicUsize::new(0)));
        let waker = Waker::from(wakes.clone());
        let mut cx = Context::from_waker(&waker);

        {
            let mut fut = rx.recv();
            assert_eq!(Pin::new(&mut fut).poll(&mut cx), Poll::Pending);
            assert_eq!(wakes.0.load(Ordering::SeqCst), 0);

            assert!(tx1.send(10));
            assert!(tx2.send(20));
            assert_eq!(wakes.0.load(Ordering::SeqCst), 1);
            assert_eq!(Pin::new(&mut fut).poll(&mut cx), Poll::Ready(Some(10)));
        }

        {
            let mut fut2 = rx.recv();
            assert_eq!(Pin::new(&mut fut2).poll(&mut cx), Poll::Ready(Some(20)));
        }

        let mut fut3 = rx.recv();
        assert_eq!(Pin::new(&mut fut3).poll(&mut cx), Poll::Pending);
        let wakes_before_drop = wakes.0.load(Ordering::SeqCst);
        drop(tx1);
        // Channel stays open while tx2 is alive.
        assert_eq!(wakes.0.load(Ordering::SeqCst), wakes_before_drop);
        assert_eq!(Pin::new(&mut fut3).poll(&mut cx), Poll::Pending);

        drop(tx2);
        // Dropping the last sender wakes the pending receiver and yields None.
        assert_eq!(wakes.0.load(Ordering::SeqCst), wakes_before_drop + 1);
        assert_eq!(Pin::new(&mut fut3).poll(&mut cx), Poll::Ready(None));
    }

    #[test]
    fn send_returns_false_after_receiver_dropped() {
        let (tx, rx) = wake_channel::<u32>();
        assert!(tx.send(1));
        drop(rx);
        assert!(!tx.send(2));
    }

    #[test]
    fn dropping_pending_recv_future_clears_stale_waker() {
        let (tx, mut rx) = wake_channel::<u32>();
        let wakes = Arc::new(CountingWake(AtomicUsize::new(0)));
        let waker = Waker::from(wakes.clone());
        let mut cx = Context::from_waker(&waker);

        {
            let mut fut = rx.recv();
            assert_eq!(Pin::new(&mut fut).poll(&mut cx), Poll::Pending);
        }
        assert!(tx.send(42));
        assert_eq!(wakes.0.load(Ordering::SeqCst), 0);
    }
}
