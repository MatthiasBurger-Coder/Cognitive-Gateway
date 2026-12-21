# ADR-025 - Offline process isolation (#317)

Decision for implementation, pending human review.

The daemon owns process creation under ADR-022. Treat worker scripts and
unspecified stdio peers as untrusted. Only the operator's pinned runtime
definition can select the explicit trusted host exception for a reviewed
stdio adapter. Never derive trust from discovery, model output or arguments.

Choose Linux bubblewrap with mandatory user, PID and network namespaces,
read-only mounts and a default-deny seccomp filter installed by the system
Python bootstrap before loading user code. No privileged container daemon
or shared service manager is required. Resource limits alone do not
isolate code. Restrict the first profile to one Python process, no writable
filesystem and an empty egress list. Reject unsupported grants. Networked
work goes through separately authorized trusted adapters with fixed
destinations. Never retry a failed sandbox on the host.

Trust the host kernel, distribution runtime, operator-owned immutable
script paths and launch policy. Code in an admitted script can be hostile.
The trusted exception has full host authority and requires independent
review. Kernel exploits, side channels and malicious host administrators
are outside this boundary.
