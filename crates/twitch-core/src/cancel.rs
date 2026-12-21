use std::sync::{Arc, Mutex, Weak};
use tokio::sync::watch;

struct CancelNode {
    tx: watch::Sender<bool>,
    children: Mutex<Vec<Weak<CancelNode>>>,
}

impl CancelNode {
    fn trigger(&self) {
        let _ = self.tx.send(true);
        let live: Vec<Arc<CancelNode>> = {
            let mut guard = match self.children.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let mut active = Vec::with_capacity(guard.len());
            guard.retain(|weak| {
                if let Some(child) = weak.upgrade() {
                    active.push(child);
                    true
                } else {
                    false
                }
            });
            active
        };
        for child in live {
            child.trigger();
        }
    }
}

/// Fan-in cooperative cancellation handle (Oxide RFD 400).
///
/// Uses `tokio::sync::watch` for async signaling and a sync `std::sync::Mutex` (never held across
/// `.await`) of `Weak` child nodes so cancellation propagates immediately to arbitrary depth
/// without spawning tasks or leaking handles.
#[derive(Clone)]
pub struct CoopCancel {
    node: Arc<CancelNode>,
    rx: watch::Receiver<bool>,
}

impl CoopCancel {
    pub fn new() -> Self {
        let (tx, rx) = watch::channel(false);
        Self {
            node: Arc::new(CancelNode {
                tx,
                children: Mutex::new(Vec::new()),
            }),
            rx,
        }
    }

    /// Creates a child handle that observes parent cancellation without propagating back up.
    pub fn child(&self) -> Self {
        let child = Self::new();
        if self.is_cancelled() {
            child.trigger();
            return child;
        }
        {
            let mut guard = match self.node.children.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.retain(|w| w.strong_count() > 0);
            guard.push(Arc::downgrade(&child.node));
        }
        // Re-check after registering to avoid a lost wake if trigger() raced with child().
        if self.is_cancelled() {
            child.trigger();
        }
        child
    }

    pub fn trigger(&self) {
        self.node.trigger();
    }

    pub fn is_cancelled(&self) -> bool {
        *self.rx.borrow()
    }

    pub async fn wait(&mut self) {
        if !*self.rx.borrow() {
            let _ = self.rx.changed().await;
        }
    }
}

impl Default for CoopCancel {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn cancel_propagates_to_clones_and_children() {
        let root = CoopCancel::new();
        let clone = root.clone();
        let mut child = root.child();
        let mut grandchild = child.child();
        assert!(!root.is_cancelled());
        assert!(!child.is_cancelled());
        assert!(!grandchild.is_cancelled());

        let waiter = tokio::spawn(async move {
            child.wait().await;
            grandchild.wait().await;
            true
        });

        tokio::time::sleep(Duration::from_millis(10)).await;
        clone.trigger();
        assert!(root.is_cancelled());
        assert!(
            tokio::time::timeout(Duration::from_secs(1), waiter)
                .await
                .unwrap()
                .unwrap()
        );
    }

    #[tokio::test]
    async fn child_cancel_does_not_cancel_parent() {
        let parent = CoopCancel::new();
        let child = parent.child();
        let grandchild = child.child();
        child.trigger();
        assert!(child.is_cancelled());
        assert!(grandchild.is_cancelled());
        assert!(!parent.is_cancelled());
    }

    #[test]
    fn child_of_already_cancelled_parent_is_cancelled() {
        let parent = CoopCancel::new();
        parent.trigger();
        let child = parent.child();
        assert!(child.is_cancelled());
    }
}
