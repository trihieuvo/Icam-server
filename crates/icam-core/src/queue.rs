use std::collections::VecDeque;

/// Hàng đợi giới hạn dung lượng, tự động bỏ gói cũ nhất khi đầy để giữ độ trễ thấp.
#[derive(Debug)]
pub struct BoundedMediaQueue<T> {
    items: VecDeque<T>,
    capacity: usize,
    dropped: u64,
}

impl<T> BoundedMediaQueue<T> {
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            items: VecDeque::with_capacity(capacity),
            capacity,
            dropped: 0,
        }
    }

    /// Đẩy một phần tử vào hàng đợi. Trả về `true` nếu phải bỏ phần tử cũ nhất.
    pub fn push(&mut self, item: T) -> bool {
        let mut dropped_oldest = false;
        if self.items.len() >= self.capacity {
            self.items.pop_front();
            self.dropped += 1;
            dropped_oldest = true;
        }
        self.items.push_back(item);
        dropped_oldest
    }

    pub fn pop(&mut self) -> Option<T> {
        self.items.pop_front()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_oldest_when_full() {
        let mut queue = BoundedMediaQueue::new(3);
        assert!(!queue.push(1));
        assert!(!queue.push(2));
        assert!(!queue.push(3));
        assert_eq!(queue.dropped(), 0);
        assert_eq!(queue.len(), 3);

        assert!(queue.push(4));
        assert_eq!(queue.dropped(), 1);
        assert_eq!(queue.pop(), Some(2));
        assert_eq!(queue.pop(), Some(3));
        assert_eq!(queue.pop(), Some(4));
        assert!(queue.is_empty());
    }

    #[test]
    fn clamps_zero_capacity_to_one() {
        let mut queue = BoundedMediaQueue::new(0);
        assert_eq!(queue.capacity(), 1);
        assert!(!queue.push("a"));
        assert!(queue.push("b"));
        assert_eq!(queue.dropped(), 1);
        assert_eq!(queue.pop(), Some("b"));
    }
}
