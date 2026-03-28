//! 디스어셈블리 모듈.

pub mod address;
pub mod analysis;
pub mod callgraph;
pub mod constants;
pub mod dataflow;
pub mod functions;
pub mod linear;
pub mod literal_pool;
pub mod loops;
pub mod output;
pub mod recursive;
pub mod xref;

pub use address::{AddressSpace, MemoryRegion};
pub use analysis::{AnalysisDb, XRef, XRefKind};
pub use linear::disassemble_linear;
pub use recursive::RecursiveDisassembler;
