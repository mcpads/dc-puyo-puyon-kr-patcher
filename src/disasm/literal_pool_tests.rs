use super::*;

#[test]
fn test_hw_register() {
    let db = AnalysisDb::new();
    let interp = LiteralPoolAnalyzer::interpret(0xA05F_8000, &db);
    assert_eq!(interp, LiteralPoolInterpretation::HardwareRegister(0xA05F_8000, "PVR_ID"));
}

#[test]
fn test_main_ram_data() {
    let db = AnalysisDb::new();
    let interp = LiteralPoolAnalyzer::interpret(0x0C100000, &db);
    assert_eq!(interp, LiteralPoolInterpretation::DataPointer(0x0C100000));
}
