#requires -Version 7.0
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Seam
{
    public sealed class Job
    {
        [DllImport("kernel32", SetLastError = true)] static extern IntPtr CreateJobObjectW(IntPtr security, IntPtr name);
        [DllImport("kernel32", SetLastError = true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
        [DllImport("kernel32", SetLastError = true)] static extern bool TerminateJobObject(IntPtr job, uint code);

        readonly IntPtr job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);

        public void Add(IntPtr process)
        {
            if (!AssignProcessToJobObject(job, process)) { throw new Win32Exception(); }
        }

        public void EndAll()
        {
            if (!TerminateJobObject(job, 1)) { throw new Win32Exception(); }
        }
    }
}
'@
