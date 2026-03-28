use super::*;

#[test]
fn test_no_overlap() {
    let mut tracker = ByteRegionTracker::new();
    tracker.register(0, 100, "A");
    tracker.register(100, 200, "B");
    assert!(tracker.check().is_ok());
}

#[test]
fn test_overlap_detected() {
    let mut tracker = ByteRegionTracker::new();
    tracker.register(0, 100, "A");
    tracker.register(50, 100, "B");
    assert!(tracker.check().is_err());
}

#[test]
fn test_same_label_overlap_allowed() {
    let mut tracker = ByteRegionTracker::new();
    tracker.register(0, 100, "A");
    tracker.register(50, 100, "A");
    assert!(tracker.check().is_ok());
}

#[test]
fn test_zero_length_ignored() {
    let mut tracker = ByteRegionTracker::new();
    tracker.register(0, 0, "A");
    assert_eq!(tracker.len(), 0);
}
