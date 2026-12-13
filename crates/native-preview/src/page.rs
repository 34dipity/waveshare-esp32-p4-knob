use device_preview::web::Page;
use std::io;

pub fn build() -> io::Result<Page> {
    Err(io::Error::other("no browser module"))
}
