# Security policy

Forge stores work records and connects to a local agent host. The host owns tool
execution, authentication and permission enforcement. Forge does not grant
additional host access or store copies of authentication credentials.

Security reports should identify the exact source/package version, affected
boundary, reproduction and impact. Report vulnerabilities privately using this
repository's GitHub vulnerability reporting when available; otherwise ask the
maintainer for a private channel without posting exploit details or secrets.

SQLite transactions and revision checks prevent accidental lost updates. They
do not isolate data from other processes running as the same OS user. Deliveries
are agent reports, not independent certification. Host sandbox/approval behavior
must be qualified for the installed host version.

No guaranteed response SLA or long-term support branch is currently promised.
