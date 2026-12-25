use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

pub fn replace(file: &Path, contents: &[u8]) -> io::Result<()> {
    let unfinished = file.with_extension("unfinished");
    let mut writer = File::create(&unfinished)?;
    writer.write_all(contents)?;
    writer.sync_all()?;
    drop(writer);
    fs::rename(&unfinished, file)
}
