fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = "../../idl/desktop";
    println!("cargo:rerun-if-changed={root}");
    let mut files = std::fs::read_dir(root)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.retain(|path| path.extension().is_some_and(|ext| ext == "proto"));
    files.sort();
    if files.is_empty() {
        return Err("no desktop protobuf files found".into());
    }
    let mut builder = volo_build::Builder::protobuf().include_dirs(vec!["../../idl".into()]);
    for file in files {
        builder = builder.add_service(file);
    }
    builder.write()?;
    Ok(())
}
