"""Trusted bootstrap. Install a native syscall allowlist before reading the job."""
import ctypes as c
import errno
import os
import sys


def restrict():
    lib = c.CDLL("libseccomp.so.2")
    lib.seccomp_init.restype = c.c_void_p
    context = c.c_void_p(lib.seccomp_init(0x00050000 | errno.EPERM))
    if not context:
        raise RuntimeError("seccomp initialization")
    # No socket, clone, exec, namespace, signal delivery or limit changes.
    allowed = """
        read readv pread64 write writev close fstat newfstatat statx lseek
        openat access readlink readlinkat getdents64 getcwd fcntl
        mmap mprotect munmap mremap madvise brk futex
        getpid gettid getuid geteuid getgid getegid uname getrandom
        clock_gettime clock_nanosleep nanosleep gettimeofday times getrusage
        rt_sigaction rt_sigprocmask rt_sigreturn sigaltstack
        poll ppoll select pselect6 sched_yield exit exit_group
    """
    for name in allowed.split():
        number = lib.seccomp_syscall_resolve_name(name.encode("ascii"))
        if number < 0 or lib.seccomp_rule_add(context, 0x7FFF0000, number, 0):
            raise RuntimeError("seccomp rule")
    if lib.seccomp_load(context):
        raise RuntimeError("seccomp load")
    lib.seccomp_release(context)


restrict()
if sys.argv.pop(1) == "stdio":
    os.write(1, b"!")
sys.argv[0] = "/job.py"
with open("/job.py", "rb") as source:
    code = compile(source.read(), "/job.py", "exec")
exec(code, {"__name__": "__main__", "__file__": "/job.py"})
