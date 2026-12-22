# Run the suite with the file owner expected for a normal Windows user.
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.Principal;
using Microsoft.Win32.SafeHandles;

public static class TestFileOwner
{
    [DllImport("advapi32.dll", SetLastError = true)]
    private static extern bool SetTokenInformation(SafeAccessTokenHandle token,
        int informationClass, ref IntPtr owner, int length);

    public static void UseCurrentUser()
    {
        using (var identity = WindowsIdentity.GetCurrent(
            TokenAccessLevels.Query | TokenAccessLevels.AdjustDefault))
        {
            var sid = new byte[identity.User.BinaryLength];
            identity.User.GetBinaryForm(sid, 0);
            var buffer = GCHandle.Alloc(sid, GCHandleType.Pinned);
            try
            {
                // TOKEN_OWNER contains one PSID. TokenOwner is information class 4.
                IntPtr owner = buffer.AddrOfPinnedObject();
                if (!SetTokenInformation(identity.AccessToken, 4, ref owner, IntPtr.Size))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            finally
            {
                buffer.Free();
            }
        }
    }
}
'@

function Test-NewFileOwner {
    $probe = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
    try {
        [IO.File]::WriteAllText($probe, 'synthetic owner probe')
        $actual = (Get-Acl -LiteralPath $probe).GetOwner([Security.Principal.SecurityIdentifier])
        $expected = [Security.Principal.WindowsIdentity]::GetCurrent().User
        return $actual.Equals($expected)
    } finally {
        Remove-Item -LiteralPath $probe
    }
}

# Elevated runners can default to an administrator group as file owner. Change
# only the default on this PowerShell process's token, inherited by test children.
if (-not (Test-NewFileOwner)) {
    Write-Host 'Runner-created files do not start with the process user as owner.'
    [TestFileOwner]::UseCurrentUser()
}
if (-not (Test-NewFileOwner)) {
    throw 'A newly created test file must be owned by the process user.'
}
Write-Host 'Verified new test files are owned by the process user.'

cargo test --locked
exit $LASTEXITCODE
