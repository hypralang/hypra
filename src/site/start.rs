//! `hypra new`: a small site to start from.

use std::path::Path;
use std::{fs, io};

macro_rules! files {
    ($($name:literal),* $(,)?) => { &[$(($name, include_str!(concat!("../../templates/site/", $name)))),*] };
}

/// The files of a new site.
pub const FILES: &[(&str, &str)] = files![
    "README.md",
    "data/posts/first-post.md",
    "data/site.json",
    "layouts/site.hypra",
    "pages/404.hypra",
    "pages/about.hypra",
    "pages/index.hypra",
    "pages/posts/[post].hypra",
    "public/favicon.svg",
    "public/styles.css",
];

/// Writes a new site into `folder`, which has to be new or empty.
pub fn create(folder: &Path) -> io::Result<()> {
    if folder.exists() && fs::read_dir(folder)?.next().is_some() {
        return Err(io::Error::other("the folder isn't empty"));
    }
    for (name, text) in FILES {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().expect("inside the folder"))?;
        fs::write(path, text)?;
    }
    fs::write(folder.join(".gitignore"), "/dist\n")
}
