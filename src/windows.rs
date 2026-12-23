use std::{
    fs::File,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
        EqualSid, GetTokenInformation, OWNER_SECURITY_INFORMATION, SECURITY_MAX_SID_SIZE,
        TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
        FILE_READ_ATTRIBUTES, FileBasicInfo, FileIdInfo, GetFileInformationByHandle,
        GetFileInformationByHandleEx,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

pub fn open_attributes(path: &std::path::Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

pub fn file_stamp(file: &File) -> io::Result<String> {
    let mut hash = blake3::Hasher::new();
    let mut wide = FILE_ID_INFO::default();
    // SAFETY: each call borrows a live file handle and writes to a matching stack value.
    unsafe {
        if GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut wide).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        ) != 0
        {
            hash.update(&wide.VolumeSerialNumber.to_le_bytes());
            hash.update(&wide.FileId.Identifier);
        } else {
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0 {
                return Err(io::Error::last_os_error());
            }
            hash.update(&info.dwVolumeSerialNumber.to_le_bytes());
            hash.update(&info.nFileIndexHigh.to_le_bytes());
            hash.update(&info.nFileIndexLow.to_le_bytes());
        }
        let mut basic = FILE_BASIC_INFO::default();
        if GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&raw mut basic).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        ) != 0
        {
            hash.update(&basic.ChangeTime.to_le_bytes());
        }
    }
    Ok(hash.finalize().to_hex()[..32].to_owned())
}

#[repr(C)]
struct UserBuffer {
    token: TOKEN_USER,
    sid: [u8; SECURITY_MAX_SID_SIZE as usize],
}

pub fn is_current_user(file: &File) -> io::Result<bool> {
    let mut process_token = null_mut();
    let mut length = 0;
    let mut user = UserBuffer {
        token: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    };
    let mut owner = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: the two SIDs point into user and descriptor until the comparison.
    // OwnedHandle takes the token exactly once. LocalFree releases the descriptor.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut process_token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = OwnedHandle::from_raw_handle(process_token);
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            (&raw mut user).cast(),
            size_of::<UserBuffer>() as u32,
            &mut length,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let result = GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let same = !owner.is_null()
            && !user.token.User.Sid.is_null()
            && EqualSid(owner, user.token.User.Sid) != 0;
        LocalFree(descriptor);
        Ok(same)
    }
}

pub fn local_drive(path: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW, System::WindowsProgramming::DRIVE_REMOTE,
    };
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is the NUL-terminated UTF-16 drive root for the duration of the call.
    unsafe { GetDriveTypeW(root.as_ptr()) != DRIVE_REMOTE }
}

pub fn registered_codex() -> Option<std::path::PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
        Storage::Packaging::Appx::{
            GetPackagePathByFullName, GetPackagesByPackageFamily, PackageFamilyNameFromFullName,
        },
    };
    const FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";
    let family: Vec<u16> = FAMILY.encode_utf16().chain(Some(0)).collect();
    let (mut count, mut length) = (0, 0);
    // SAFETY: first call queries buffer sizes for the current user's registrations.
    let status = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            ptr::null_mut(),
            &mut length,
            ptr::null_mut(),
        )
    };
    if status != ERROR_INSUFFICIENT_BUFFER || count == 0 || count > 128 || length > 65536 {
        return None;
    }
    let mut names = vec![ptr::null_mut(); count as usize];
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: buffers have the sizes returned by the first call.
    if unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            names.as_mut_ptr(),
            &mut length,
            buffer.as_mut_ptr(),
        )
    } != ERROR_SUCCESS
    {
        return None;
    }
    for name in names.into_iter().take(count as usize) {
        if name.is_null() {
            continue;
        }
        let mut family_length = 256;
        let mut actual_family = vec![0u16; family_length as usize];
        // SAFETY: name points into the live package-name buffer.
        if unsafe {
            PackageFamilyNameFromFullName(name, &mut family_length, actual_family.as_mut_ptr())
        } != ERROR_SUCCESS
            || actual_family.get(..family.len()) != Some(family.as_slice())
        {
            continue;
        }
        let mut path_length = 0;
        // SAFETY: query required path length for the registered package.
        let status = unsafe { GetPackagePathByFullName(name, &mut path_length, ptr::null_mut()) };
        if status != ERROR_INSUFFICIENT_BUFFER || path_length == 0 || path_length > 32768 {
            continue;
        }
        let mut path = vec![0u16; path_length as usize];
        // SAFETY: path has the requested capacity.
        if unsafe { GetPackagePathByFullName(name, &mut path_length, path.as_mut_ptr()) }
            != ERROR_SUCCESS
        {
            continue;
        }
        let Some(end) = path.iter().position(|c| *c == 0) else {
            continue;
        };
        let Ok(root) = PathBuf::from(OsString::from_wide(&path[..end])).canonicalize() else {
            continue;
        };
        let Ok(exe) = root.join("app/resources/codex.exe").canonicalize() else {
            continue;
        };
        if root.is_absolute() && local_drive(&root) && exe.starts_with(&root) && exe.is_file() {
            return Some(exe);
        }
    }
    None
}
