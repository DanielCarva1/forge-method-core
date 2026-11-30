# Security policy

Forge stores work records and connects to a local agent host. The host owns tool
execution and permission enforcement. Installed-agent authentication remains with
that agent. API keys entered in Forge are stored in the current Windows user's
Credential Manager, not in preferences, SQLite, projects or reports. The selected
key is passed only to the OpenCode child process environment. Processes running
as the same OS user are not isolated from one another by this mechanism.

The ACP client grants only the explicit one-time permission selected by the
person. A missing one-time option, unsupported client request or cancellation
never becomes persistent approval. Forge does not request additional host access.
Saved conversations are bound to their execution connection; older profiles
without a host identifier belong to Codex. Switching providers does not silently
reuse a conversation from a different host.

Security reports should identify the exact source/package version, affected
boundary, reproduction and impact. Report vulnerabilities privately using this
repository's GitHub vulnerability reporting when available; otherwise ask the
maintainer for a private channel without posting exploit details or secrets.

SQLite transactions and revision checks prevent accidental lost updates. They
do not isolate data from other processes running as the same OS user. Deliveries
are agent reports, not independent certification. Host sandbox/approval behavior
must be qualified for the installed host version.

No guaranteed response SLA or long-term support branch is currently promised.
