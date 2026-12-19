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
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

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
