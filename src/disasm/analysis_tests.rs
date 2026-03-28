use super::*;

#[test]
fn test_mark_function() {
    let mut db = AnalysisDb::new();
    db.mark_function(0x0C000000, Some("main".into()));
    assert!(db.functions.contains(&0x0C000000));
    assert_eq!(db.labels.get(&0x0C000000), Some(&"main".to_string()));
}
