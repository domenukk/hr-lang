//! `wasi:filesystem@0.3.0` — File I/O via descriptor resources.
//!
//! The `descriptor` resource wraps a VFS file descriptor. In P3, file I/O
//! uses `stream<u8>` and `future<result<_, error-code>>` — we implement
//! these as synchronous blocking operations backed by `platform::fd_*`.
//!
//! Most descriptor methods are `async func` in the WIT spec; here they
//! are regular blocking calls.

use alloc::{string::String, vec::Vec};

use super::{ByteStream, ErrorCode, Future, WasiResult};
use crate::platform;

// ── Types from wasi:filesystem/types@0.3.0 ──────────────────────────────────

/// File size in bytes.
pub type Filesize = u64;

/// Number of hard links to an inode.
pub type LinkCount = u64;

/// Descriptor type (file, directory, etc.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DescriptorType {
    BlockDevice = 0,
    CharacterDevice = 1,
    Directory = 2,
    Fifo = 3,
    SymbolicLink = 4,
    RegularFile = 5,
    Socket = 6,
    Other = 7,
}

/// Flags controlling how a file is opened / accessed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DescriptorFlags {
    pub read: bool,
    pub write: bool,
    pub integrity_sync_data: bool,
    pub integrity_sync_content: bool,
    pub mutate_directory: bool,
}

impl DescriptorFlags {
    pub const READ_ONLY: Self = Self {
        read: true,
        write: false,
        integrity_sync_data: false,
        integrity_sync_content: false,
        mutate_directory: false,
    };
    pub const READ_WRITE: Self = Self {
        read: true,
        write: true,
        integrity_sync_data: false,
        integrity_sync_content: false,
        mutate_directory: false,
    };
}

/// File metadata.
#[derive(Debug, Clone)]
pub struct DescriptorStat {
    pub descriptor_type: DescriptorType,
    pub link_count: LinkCount,
    pub size: Filesize,
}

/// Open flags for `open-at`.
#[derive(Debug, Clone, Copy, Default)]
pub struct OpenFlags {
    pub create: bool,
    pub directory: bool,
    pub exclusive: bool,
    pub truncate: bool,
}

/// Directory entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub entry_type: DescriptorType,
    pub name: String,
}

/// Filesystem advice for `advise()`. All variants are no-ops on ExFAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Advice {
    Normal = 0,
    Sequential = 1,
    Random = 2,
    WillNeed = 3,
    DontNeed = 4,
    NoReuse = 5,
}

/// Hash value for metadata-hash operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetadataHashValue {
    pub lower: u64,
    pub upper: u64,
}

/// Timestamp control for `set-times`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewTimestamp {
    NoChange,
    Now,
    Timestamp(u64),
}

/// Seek whence constant for SEEK_SET.
const SEEK_SET: i32 = 0;
/// Seek whence constant for SEEK_END.
const SEEK_END: i32 = 2;

/// Debug message for unsupported ExFAT operations.
const EXFAT_NOT_SUPPORTED_MSG: &[u8] = b"[P3-FS] operation not supported on ExFAT\n";

// ── Descriptor resource ─────────────────────────────────────────────────────

/// A file or directory descriptor backed by a VFS file descriptor.
///
/// This is the P3 `descriptor` resource. Each method corresponds to a
/// WIT-defined function on the resource.
pub struct Descriptor {
    /// The underlying VFS file descriptor.
    fd: i32,
    /// Whether this descriptor is open.
    open: bool,
    /// Type of this descriptor.
    dtype: DescriptorType,
}

impl Descriptor {
    /// Create a descriptor wrapping a VFS fd.
    pub fn new(fd: i32, dtype: DescriptorType) -> Self {
        Descriptor {
            fd,
            open: true,
            dtype,
        }
    }

    /// Create the preopened root directory descriptor.
    pub fn preopened_root() -> Self {
        Descriptor {
            fd: 3,
            open: true,
            dtype: DescriptorType::Directory,
        }
    }

    /// Get the raw fd (for passing to platform functions).
    pub fn raw_fd(&self) -> i32 {
        self.fd
    }

    /// `read-via-stream(offset: filesize) -> (stream<u8>, future<result<_, error-code>>)`
    ///
    /// Returns a byte stream for reading file contents starting at `offset` (including `offset == 0`).
    /// The future resolves with success/failure when the stream is exhausted.
    pub fn read_via_stream(&self, offset: Filesize) -> (ByteStream, Future<WasiResult<()>>) {
        if !self.open {
            return (
                ByteStream::from_bytes(&[]),
                Future::ready(Err(ErrorCode::BadF)),
            );
        }
        let Ok(seek_offset) = i64::try_from(offset) else {
            platform::debug(b"[P3-FS] read_via_stream offset overflows i64\n");
            return (
                ByteStream::from_bytes(&[]),
                Future::ready(Err(ErrorCode::Overflow)),
            );
        };
        // Always seek to the requested offset (including 0) before creating the stream.
        let result = platform::fd_seek(self.fd, seek_offset, SEEK_SET);
        if result < 0 {
            platform::debug(b"[P3-FS] read_via_stream seek failed\n");
            return (
                ByteStream::from_bytes(&[]),
                Future::ready(Err(ErrorCode::Io)),
            );
        }
        (ByteStream::from_fd(self.fd), Future::ready(Ok(())))
    }

    /// `write-via-stream(data: stream<u8>, offset: filesize) -> future<result<_, error-code>>`
    ///
    /// Seeks to `offset` (including `offset == 0`) and writes `data` to the file.
    pub fn write_via_stream(&self, data: &[u8], offset: Filesize) -> Future<WasiResult<()>> {
        if !self.open {
            return Future::ready(Err(ErrorCode::BadF));
        }
        let Ok(seek_offset) = i64::try_from(offset) else {
            platform::debug(b"[P3-FS] write_via_stream offset overflows i64\n");
            return Future::ready(Err(ErrorCode::Overflow));
        };
        let seek_result = platform::fd_seek(self.fd, seek_offset, SEEK_SET);
        if seek_result < 0 {
            platform::debug(b"[P3-FS] write_via_stream seek failed\n");
            return Future::ready(Err(ErrorCode::Io));
        }
        let result = platform::fd_write(self.fd, data);
        if result < 0 {
            platform::debug(b"[P3-FS] write_via_stream write failed\n");
            Future::ready(Err(ErrorCode::Io))
        } else {
            Future::ready(Ok(()))
        }
    }

    /// `get-type() -> result<descriptor-type, error-code>`
    pub fn get_type(&self) -> WasiResult<DescriptorType> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        Ok(self.dtype)
    }

    /// `stat() -> result<descriptor-stat, error-code>`
    pub fn stat(&self) -> WasiResult<DescriptorStat> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        let mut file_size: u64 = 0;
        let ret = platform::fd_filestat(self.fd, &mut file_size);
        if ret < 0 {
            platform::debug(b"[P3-FS] stat fd_filestat failed\n");
        }
        Ok(DescriptorStat {
            descriptor_type: self.dtype,
            link_count: 1,
            size: if ret == 0 { file_size } else { 0 },
        })
    }

    /// `stat-at(path) -> result<descriptor-stat, error-code>`
    ///
    /// Opens the path, stats it, then closes the temporary descriptor.
    pub fn stat_at(&self, path: &[u8]) -> WasiResult<DescriptorStat> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        if self.dtype != DescriptorType::Directory {
            return Err(ErrorCode::NotDir);
        }
        let mut host_path = [0u8; 384];
        sanitize_p3_sandbox_path(path, &mut host_path)?;
        let child_fd = platform::path_open(&host_path);
        if child_fd < 0 {
            platform::debug(b"[P3-FS] stat_at path_open failed\n");
            return Err(ErrorCode::NoEnt);
        }
        let child = Descriptor::new(child_fd as i32, DescriptorType::RegularFile);
        child.stat()
    }

    /// `set-times(atim, mtim) -> result<_, error-code>`
    ///
    /// ExFAT VFS does not support setting timestamps at runtime.
    pub fn set_times(&self, _atim: NewTimestamp, _mtim: NewTimestamp) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `get-flags() -> result<descriptor-flags, error-code>`
    ///
    /// Returns flags based on descriptor type. Directories are read-only;
    /// regular files are read-write.
    pub fn get_flags(&self) -> WasiResult<DescriptorFlags> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        match self.dtype {
            DescriptorType::Directory => Ok(DescriptorFlags::READ_ONLY),
            _ => Ok(DescriptorFlags::READ_WRITE),
        }
    }

    /// `set-size(size) -> result<_, error-code>`
    ///
    /// ExFAT VFS does not support truncation/extension at runtime.
    pub fn set_size(&self, _size: Filesize) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `open-at(path-flags, path, open-flags, flags) -> result<descriptor, error-code>`
    ///
    /// Opens a file relative to this descriptor's directory.
    pub fn open_at(
        &self,
        path: &[u8],
        _open_flags: OpenFlags,
        _flags: DescriptorFlags,
    ) -> WasiResult<Descriptor> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        if self.dtype != DescriptorType::Directory {
            return Err(ErrorCode::NotDir);
        }

        let mut host_path = [0u8; 384];
        sanitize_p3_sandbox_path(path, &mut host_path)?;
        let result = platform::path_open(&host_path);
        if result < 0 {
            Err(ErrorCode::NoEnt)
        } else {
            Ok(Descriptor::new(result as i32, DescriptorType::RegularFile))
        }
    }

    /// `create-directory-at(path) -> result<_, error-code>`
    ///
    /// ExFAT VFS cannot create directories at runtime.
    pub fn create_directory_at(&self, _path: &[u8]) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `remove-directory-at(path) -> result<_, error-code>`
    ///
    /// ExFAT VFS cannot remove directories at runtime.
    pub fn remove_directory_at(&self, _path: &[u8]) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `rename-at(old, new-desc, new-path) -> result<_, error-code>`
    ///
    /// ExFAT VFS does not support rename at runtime.
    pub fn rename_at(
        &self,
        _old: &[u8],
        _new_desc: &Descriptor,
        _new_path: &[u8],
    ) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `unlink-file-at(path) -> result<_, error-code>`
    ///
    /// ExFAT VFS does not support unlinking files at runtime.
    pub fn unlink_file_at(&self, _path: &[u8]) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `link-at(old-path, new-desc, new-path) -> result<_, error-code>`
    ///
    /// ExFAT has no hard links.
    pub fn link_at(
        &self,
        _old_path: &[u8],
        _new_desc: &Descriptor,
        _new_path: &[u8],
    ) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `symlink-at(old-path, new-path) -> result<_, error-code>`
    ///
    /// ExFAT has no symbolic links.
    pub fn symlink_at(&self, _old_path: &str, _new_path: &[u8]) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `readlink-at(path) -> result<string, error-code>`
    ///
    /// ExFAT has no symbolic links.
    pub fn readlink_at(&self, _path: &[u8]) -> WasiResult<String> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        platform::debug(EXFAT_NOT_SUPPORTED_MSG);
        Err(ErrorCode::NotSup)
    }

    /// `read-directory() -> result<list<directory-entry>, error-code>`
    ///
    /// Returns a list of directory entries.
    /// VFS does not support directory enumeration yet — returns an empty listing.
    pub fn read_directory(&self) -> WasiResult<Vec<DirectoryEntry>> {
        if !self.open || self.dtype != DescriptorType::Directory {
            return Err(ErrorCode::NotDir);
        }
        // VFS does not support directory enumeration yet — return empty listing.
        // The underlying ExFAT driver handles files individually via path_open;
        // readdir would require kernel VFS iteration support.
        Ok(Vec::new())
    }

    /// `is-same-object(other) -> bool`
    ///
    /// Compares two descriptors by their underlying fd values.
    pub fn is_same_object(&self, other: &Descriptor) -> bool {
        self.fd == other.fd
    }

    /// `metadata-hash() -> result<metadata-hash-value, error-code>`
    ///
    /// Produces a hash from the fd and file size. Not cryptographic.
    pub fn metadata_hash(&self) -> WasiResult<MetadataHashValue> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        let stat = self.stat()?;
        Ok(MetadataHashValue {
            lower: self.fd as u64,
            upper: stat.size,
        })
    }

    /// `metadata-hash-at(path) -> result<metadata-hash-value, error-code>`
    ///
    /// Opens the path, computes its metadata hash, then closes it.
    pub fn metadata_hash_at(&self, path: &[u8]) -> WasiResult<MetadataHashValue> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        if self.dtype != DescriptorType::Directory {
            return Err(ErrorCode::NotDir);
        }
        let mut host_path = [0u8; 384];
        sanitize_p3_sandbox_path(path, &mut host_path)?;
        let child_fd = platform::path_open(&host_path);
        if child_fd < 0 {
            platform::debug(b"[P3-FS] metadata_hash_at path_open failed\n");
            return Err(ErrorCode::NoEnt);
        }
        let child = Descriptor::new(child_fd as i32, DescriptorType::RegularFile);
        child.metadata_hash()
    }

    /// `advise(offset, len, advice) -> result<_, error-code>`
    ///
    /// No-op on ExFAT — all advice variants are silently accepted.
    pub fn advise(&self, _offset: Filesize, _len: Filesize, _advice: Advice) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        Ok(())
    }

    /// `sync() -> result<_, error-code>` (async in P3, blocking here)
    pub fn sync(&self) -> WasiResult<()> {
        if !self.open {
            return Err(ErrorCode::BadF);
        }
        Ok(()) // ExFAT writes are synchronous
    }

    /// `sync-data() -> result<_, error-code>`
    ///
    /// Same as `sync()` — ExFAT writes are synchronous.
    pub fn sync_data(&self) -> WasiResult<()> {
        self.sync()
    }

    /// `append-via-stream(data) -> future<result<_, error-code>>`
    ///
    /// Seeks to the end of the file then writes the data.
    pub fn append_via_stream(&self, data: &[u8]) -> Future<WasiResult<()>> {
        if !self.open {
            return Future::ready(Err(ErrorCode::BadF));
        }
        let seek_result = platform::fd_seek(self.fd, 0, SEEK_END);
        if seek_result < 0 {
            platform::debug(b"[P3-FS] append_via_stream seek failed\n");
            return Future::ready(Err(ErrorCode::Io));
        }
        let write_result = platform::fd_write(self.fd, data);
        if write_result < 0 {
            platform::debug(b"[P3-FS] append_via_stream write failed\n");
            Future::ready(Err(ErrorCode::Io))
        } else {
            Future::ready(Ok(()))
        }
    }
}

fn sanitize_p3_sandbox_path(path: &[u8], out: &mut [u8; 384]) -> WasiResult<()> {
    let trimmed = match path.strip_suffix(&[0]) {
        Some(stripped) => stripped,
        None => path,
    };
    match crate::wasi::resolve_active_sandbox_path(trimmed, out) {
        Ok(_) => Ok(()),
        Err(code) if code == crate::wasi::ERRNO_NOTCAPABLE => Err(ErrorCode::Perm),
        Err(code) => {
            let msg = alloc::format!("[P3-FS] sandbox path rejected (errno={code})\n");
            platform::debug(msg.as_bytes());
            Err(ErrorCode::Inval)
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        if self.open && self.fd >= 4 {
            platform::fd_close(self.fd);
            self.open = false;
        }
    }
}

// ── Preopens ────────────────────────────────────────────────────────────────

/// `wasi:filesystem/preopens@0.3.0`
pub mod preopens {
    use super::*;

    /// `get-directories() -> list<(descriptor, string)>`
    ///
    /// Returns the list of preopened directories.
    /// HR-OS preopens the root directory `/`.
    pub fn get_directories() -> Vec<(Descriptor, String)> {
        alloc::vec![(Descriptor::preopened_root(), String::from("/"))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preopened_root_descriptor() {
        let desc = Descriptor::preopened_root();
        assert_eq!(desc.raw_fd(), 3);
        assert_eq!(desc.get_type().unwrap(), DescriptorType::Directory);
    }

    #[test]
    fn test_get_directories_returns_root() {
        let dirs = preopens::get_directories();
        assert_eq!(dirs.len(), 1);
        let (desc, path) = &dirs[0];
        assert_eq!(desc.raw_fd(), 3);
        assert_eq!(path, "/");
    }

    #[test]
    fn test_descriptor_flags_constants() {
        let ro = DescriptorFlags::READ_ONLY;
        assert!(ro.read);
        assert!(!ro.write);
        assert!(!ro.integrity_sync_data);
        assert!(!ro.integrity_sync_content);
        assert!(!ro.mutate_directory);

        let rw = DescriptorFlags::READ_WRITE;
        assert!(rw.read);
        assert!(rw.write);
        assert!(!rw.integrity_sync_data);
        assert!(!rw.integrity_sync_content);
        assert!(!rw.mutate_directory);
    }

    #[test]
    fn test_descriptor_new_has_correct_type() {
        let file_desc = Descriptor::new(42, DescriptorType::RegularFile);
        assert_eq!(file_desc.raw_fd(), 42);
        assert_eq!(file_desc.get_type().unwrap(), DescriptorType::RegularFile);

        let dir_desc = Descriptor::new(5, DescriptorType::Directory);
        assert_eq!(dir_desc.get_type().unwrap(), DescriptorType::Directory);
    }

    #[test]
    fn test_open_flags_default_all_false() {
        let flags = OpenFlags::default();
        assert!(!flags.create);
        assert!(!flags.directory);
        assert!(!flags.exclusive);
        assert!(!flags.truncate);
    }

    // ── New tests for Task 1 ────────────────────────────────────────────

    #[test]
    fn test_get_flags_directory_is_read_only() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        let flags = desc.get_flags().unwrap();
        assert_eq!(flags, DescriptorFlags::READ_ONLY);
    }

    #[test]
    fn test_get_flags_regular_file_is_read_write() {
        let desc = Descriptor::new(10, DescriptorType::RegularFile);
        let flags = desc.get_flags().unwrap();
        assert_eq!(flags, DescriptorFlags::READ_WRITE);
    }

    #[test]
    fn test_is_same_object_equal_fds() {
        let desc_a = Descriptor::new(42, DescriptorType::RegularFile);
        let desc_b = Descriptor::new(42, DescriptorType::RegularFile);
        assert!(desc_a.is_same_object(&desc_b));
    }

    #[test]
    fn test_is_same_object_different_fds() {
        let desc_a = Descriptor::new(10, DescriptorType::RegularFile);
        let desc_b = Descriptor::new(20, DescriptorType::RegularFile);
        assert!(!desc_a.is_same_object(&desc_b));
    }

    #[test]
    fn test_advise_noop_returns_ok() {
        let desc = Descriptor::new(10, DescriptorType::RegularFile);
        assert!(desc.advise(0, 100, Advice::Normal).is_ok());
        assert!(desc.advise(0, 100, Advice::Sequential).is_ok());
        assert!(desc.advise(0, 100, Advice::Random).is_ok());
        assert!(desc.advise(0, 100, Advice::WillNeed).is_ok());
        assert!(desc.advise(0, 100, Advice::DontNeed).is_ok());
        assert!(desc.advise(0, 100, Advice::NoReuse).is_ok());
    }

    #[test]
    fn test_sync_data_delegates_to_sync() {
        let desc = Descriptor::new(10, DescriptorType::RegularFile);
        assert!(desc.sync_data().is_ok());
    }

    #[test]
    fn test_set_times_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::RegularFile);
        assert_eq!(
            desc.set_times(NewTimestamp::NoChange, NewTimestamp::Now),
            Err(ErrorCode::NotSup)
        );
    }

    #[test]
    fn test_set_size_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::RegularFile);
        assert_eq!(desc.set_size(1024), Err(ErrorCode::NotSup));
    }

    #[test]
    fn test_create_directory_at_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        assert_eq!(
            desc.create_directory_at(b"subdir\0"),
            Err(ErrorCode::NotSup)
        );
    }

    #[test]
    fn test_remove_directory_at_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        assert_eq!(
            desc.remove_directory_at(b"subdir\0"),
            Err(ErrorCode::NotSup)
        );
    }

    #[test]
    fn test_rename_at_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        let other = Descriptor::new(11, DescriptorType::Directory);
        assert_eq!(
            desc.rename_at(b"old\0", &other, b"new\0"),
            Err(ErrorCode::NotSup)
        );
    }

    #[test]
    fn test_unlink_file_at_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        assert_eq!(desc.unlink_file_at(b"file\0"), Err(ErrorCode::NotSup));
    }

    #[test]
    fn test_link_at_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        let other = Descriptor::new(11, DescriptorType::Directory);
        assert_eq!(
            desc.link_at(b"old\0", &other, b"new\0"),
            Err(ErrorCode::NotSup)
        );
    }

    #[test]
    fn test_symlink_at_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        assert_eq!(desc.symlink_at("target", b"link\0"), Err(ErrorCode::NotSup));
    }

    #[test]
    fn test_readlink_at_returns_not_sup() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        assert_eq!(desc.readlink_at(b"link\0"), Err(ErrorCode::NotSup));
    }

    #[test]
    fn test_advice_enum_values() {
        assert_eq!(Advice::Normal as u8, 0);
        assert_eq!(Advice::Sequential as u8, 1);
        assert_eq!(Advice::Random as u8, 2);
        assert_eq!(Advice::WillNeed as u8, 3);
        assert_eq!(Advice::DontNeed as u8, 4);
        assert_eq!(Advice::NoReuse as u8, 5);
    }

    #[test]
    fn test_new_timestamp_variants() {
        let no_change = NewTimestamp::NoChange;
        let now = NewTimestamp::Now;
        let ts = NewTimestamp::Timestamp(1234567890);
        assert_eq!(no_change, NewTimestamp::NoChange);
        assert_eq!(now, NewTimestamp::Now);
        assert_eq!(ts, NewTimestamp::Timestamp(1234567890));
        assert_ne!(no_change, now);
    }

    #[test]
    fn test_metadata_hash_value_fields() {
        let hash = MetadataHashValue {
            lower: 42,
            upper: 100,
        };
        assert_eq!(hash.lower, 42);
        assert_eq!(hash.upper, 100);
        let same = MetadataHashValue {
            lower: 42,
            upper: 100,
        };
        assert_eq!(hash, same);
    }

    #[test]
    fn test_descriptor_flags_equality() {
        assert_eq!(DescriptorFlags::READ_ONLY, DescriptorFlags::READ_ONLY);
        assert_ne!(DescriptorFlags::READ_ONLY, DescriptorFlags::READ_WRITE);
    }

    // ── Comprehensive filesystem tests ──────────────────────────────────

    #[test]
    fn test_descriptor_type_enum_repr_values() {
        assert_eq!(DescriptorType::BlockDevice as u8, 0);
        assert_eq!(DescriptorType::CharacterDevice as u8, 1);
        assert_eq!(DescriptorType::Directory as u8, 2);
        assert_eq!(DescriptorType::Fifo as u8, 3);
        assert_eq!(DescriptorType::SymbolicLink as u8, 4);
        assert_eq!(DescriptorType::RegularFile as u8, 5);
        assert_eq!(DescriptorType::Socket as u8, 6);
        assert_eq!(DescriptorType::Other as u8, 7);
    }

    #[test]
    fn test_descriptor_type_all_variants_with_descriptor() {
        let types = [
            DescriptorType::BlockDevice,
            DescriptorType::CharacterDevice,
            DescriptorType::Directory,
            DescriptorType::Fifo,
            DescriptorType::SymbolicLink,
            DescriptorType::RegularFile,
            DescriptorType::Socket,
            DescriptorType::Other,
        ];
        for (i, dtype) in types.iter().enumerate() {
            let desc = Descriptor::new(100 + i as i32, *dtype);
            assert_eq!(desc.get_type().unwrap(), *dtype);
            assert_eq!(desc.raw_fd(), 100 + i as i32);
        }
    }

    #[test]
    fn test_descriptor_flags_custom_construction() {
        let flags = DescriptorFlags {
            read: true,
            write: true,
            integrity_sync_data: true,
            integrity_sync_content: true,
            mutate_directory: true,
        };
        assert!(flags.read);
        assert!(flags.write);
        assert!(flags.integrity_sync_data);
        assert!(flags.integrity_sync_content);
        assert!(flags.mutate_directory);
    }

    #[test]
    fn test_get_flags_for_all_descriptor_types() {
        // Directory → READ_ONLY; everything else → READ_WRITE
        let desc_dir = Descriptor::new(10, DescriptorType::Directory);
        assert_eq!(desc_dir.get_flags().unwrap(), DescriptorFlags::READ_ONLY);

        let non_dir_types = [
            DescriptorType::RegularFile,
            DescriptorType::BlockDevice,
            DescriptorType::CharacterDevice,
            DescriptorType::Fifo,
            DescriptorType::SymbolicLink,
            DescriptorType::Socket,
            DescriptorType::Other,
        ];
        for dtype in &non_dir_types {
            let desc = Descriptor::new(10, *dtype);
            assert_eq!(desc.get_flags().unwrap(), DescriptorFlags::READ_WRITE);
        }
    }

    #[test]
    fn test_directory_entry_construction() {
        let entry = DirectoryEntry {
            entry_type: DescriptorType::RegularFile,
            name: String::from("test.txt"),
        };
        assert_eq!(entry.entry_type, DescriptorType::RegularFile);
        assert_eq!(entry.name, "test.txt");
    }

    #[test]
    fn test_descriptor_stat_construction() {
        let stat = DescriptorStat {
            descriptor_type: DescriptorType::RegularFile,
            link_count: 3,
            size: 4096,
        };
        assert_eq!(stat.descriptor_type, DescriptorType::RegularFile);
        assert_eq!(stat.link_count, 3);
        assert_eq!(stat.size, 4096);
    }

    #[test]
    fn test_read_directory_on_regular_file_fails() {
        let desc = Descriptor::new(10, DescriptorType::RegularFile);
        let result = desc.read_directory();
        assert_eq!(result, Err(ErrorCode::NotDir));
    }

    #[test]
    fn test_read_directory_on_directory_returns_empty() {
        let desc = Descriptor::new(10, DescriptorType::Directory);
        let entries = desc.read_directory().unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn test_sync_and_sync_data_succeed() {
        let desc = Descriptor::new(10, DescriptorType::RegularFile);
        assert!(desc.sync().is_ok());
        assert!(desc.sync_data().is_ok());
    }

    #[test]
    fn test_open_flags_custom() {
        let flags = OpenFlags {
            create: true,
            directory: false,
            exclusive: true,
            truncate: true,
        };
        assert!(flags.create);
        assert!(!flags.directory);
        assert!(flags.exclusive);
        assert!(flags.truncate);
    }

    #[test]
    fn test_filesize_type_alias() {
        let size: Filesize = u64::MAX;
        assert_eq!(size, u64::MAX);
    }

    #[test]
    fn test_link_count_type_alias() {
        let count: LinkCount = 42;
        assert_eq!(count, 42u64);
    }

    #[test]
    fn test_read_and_write_via_stream_honor_zero_and_nonzero_offsets() {
        use core::sync::atomic::Ordering;

        use crate::platform::test_stubs::{
            MockPlatformGuard, LAST_SEEK_OFFSET, LAST_SEEK_WHENCE, MOCK_FILE_CURSOR, MOCK_FILE_FD,
            MOCK_SEEK_COUNT,
        };

        let _guard = MockPlatformGuard::acquire();
        const TEST_FD: i32 = 42;
        MOCK_FILE_FD.store(TEST_FD, Ordering::SeqCst);
        let desc = Descriptor::new(TEST_FD, DescriptorType::RegularFile);

        // Initial write at offset 0 fills "ABCDEFGH" and advances cursor to 8.
        assert_eq!(desc.write_via_stream(b"ABCDEFGH", 0).get(), Some(Ok(())));
        assert_eq!(MOCK_SEEK_COUNT.load(Ordering::SeqCst), 1);
        assert_eq!(LAST_SEEK_OFFSET.load(Ordering::SeqCst), 0);
        assert_eq!(LAST_SEEK_WHENCE.load(Ordering::SeqCst), SEEK_SET);
        assert_eq!(MOCK_FILE_CURSOR.load(Ordering::SeqCst), 8);

        // Overwrite at offset 0 MUST seek back to 0 (not append at cursor 8!).
        assert_eq!(desc.write_via_stream(b"XY", 0).get(), Some(Ok(())));
        assert_eq!(MOCK_SEEK_COUNT.load(Ordering::SeqCst), 2);
        assert_eq!(LAST_SEEK_OFFSET.load(Ordering::SeqCst), 0);

        // Overwrite at offset 4 updates bytes [4..6) to "ZZ".
        assert_eq!(desc.write_via_stream(b"ZZ", 4).get(), Some(Ok(())));
        assert_eq!(MOCK_SEEK_COUNT.load(Ordering::SeqCst), 3);
        assert_eq!(LAST_SEEK_OFFSET.load(Ordering::SeqCst), 4);
        assert_eq!(MOCK_FILE_CURSOR.load(Ordering::SeqCst), 6);

        // Read from offset 0 MUST seek back to 0 and read the full updated "XYCDZZGH".
        let (stream, fut) = desc.read_via_stream(0);
        assert_eq!(fut.get(), Some(Ok(())));
        assert_eq!(MOCK_SEEK_COUNT.load(Ordering::SeqCst), 4);
        assert_eq!(LAST_SEEK_OFFSET.load(Ordering::SeqCst), 0);
        assert_eq!(stream.fd, Some(TEST_FD));
        let mut buf = [0u8; 8];
        let n = platform::fd_read(stream.fd.unwrap(), &mut buf);
        assert_eq!(n, 8);
        assert_eq!(&buf, b"XYCDZZGH");

        // Overflowing i64::MAX offset is rejected cleanly without wrapping to -1.
        assert_eq!(
            desc.write_via_stream(b"!", u64::MAX).get(),
            Some(Err(ErrorCode::Overflow))
        );
        assert_eq!(
            desc.read_via_stream(u64::MAX).1.get(),
            Some(Err(ErrorCode::Overflow))
        );
    }
}
