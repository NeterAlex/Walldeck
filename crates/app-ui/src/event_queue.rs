use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

struct QueueInner<T> {
    items: VecDeque<T>,
    waker: Option<Waker>,
    closed: bool,
}

/// Zero-dependency async MPSC wake queue that wakes GPUI's foreground executor
/// directly via `Waker::wake()` with zero polling and zero idle CPU usage.
pub struct WakeSender<T> {
    inner: Arc<Mutex<QueueInner<T>>>,
}

impl<T> Clone for WakeSender<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> WakeSender<T> {
    pub fn send(&self, value: T) {
        let waker = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.closed {
                return;
            }
            guard.items.push_back(value);
            guard.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

pub struct WakeReceiver<T> {
    inner: Arc<Mutex<QueueInner<T>>>,
}

impl<T> WakeReceiver<T> {
    pub fn next(&self) -> NextFuture<'_, T> {
        NextFuture {
            inner: &self.inner,
        }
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
            guard.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

pub fn wake_channel<T>() -> (WakeSender<T>, WakeReceiver<T>) {
    let inner = Arc::new(Mutex::new(QueueInner {
        items: VecDeque::new(),
        waker: None,
        closed: false,
    }));
    (
        WakeSender {
            inner: inner.clone(),
        },
        WakeReceiver { inner },
    )
}
