//! Read byte-for-byte data from the main executable's standard PE resources.
use windows::{
    Win32::System::LibraryLoader::{
        FindResourceW, GetModuleHandleW, LoadResource, LockResource, SizeofResource,
    },
    core::{Error, PCWSTR, Result},
};

pub fn read(id: u16) -> Result<&'static [u8]> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        // MAKEINTRESOURCEW: values below 65536 are resource IDs, not pointers.
        let name = PCWSTR(id as usize as *const u16);
        let kind = PCWSTR(10usize as *const u16); // RT_RCDATA
        let found = FindResourceW(Some(module), name, kind);
        if found.0.is_null() {
            return Err(Error::from_thread());
        }
        let size = SizeofResource(Some(module), found) as usize;
        let loaded = LoadResource(Some(module), found)?;
        let data = LockResource(loaded).cast::<u8>();
        if data.is_null() {
            return Err(Error::from_thread());
        }
        // The main executable remains mapped for the lifetime of the process.
        Ok(std::slice::from_raw_parts(data, size))
    }
}
