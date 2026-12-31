use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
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
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.sender_count = guard.sender_count.saturating_add(1);
        drop(guard);
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> Drop for WakeSender<T> {
    fn drop(&mut self) {
        let waker = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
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
    pub fn send(&self, value: T) -> bool {
        let waker = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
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
    pub fn next(&mut self) -> NextFuture<'_, T> {
        NextFuture { inner: &self.inner }
    }
}

impl<T> Drop for WakeReceiver<T> {
    fn drop(&mut self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.closed = true;
        guard.items.clear();
        guard.waker.take();
    }
}

pub struct NextFuture<'a, T> {
    inner: &'a Arc<Mutex<QueueInner<T>>>,
}

impl<T> Future for NextFuture<'_, T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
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
