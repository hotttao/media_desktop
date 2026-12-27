//! Volo generates the client and server from the same local Protobuf schema.
include!(concat!(env!("OUT_DIR"), "/volo_gen.rs"));

pub use self::volo_gen::desktop;
