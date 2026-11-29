# Security

Report suspected vulnerabilities through
[GitHub private vulnerability reporting](https://github.com/RauhanAhmed/FerriTeX/security/advisories/new)
or email [hello@rauhanahmed.in](mailto:hello@rauhanahmed.in) if private reporting
is unavailable. Include the affected release and platform, the impact, and
enough information to diagnose it. Please don't post security reports or
private documents in public issues.

The fast compiler does not intentionally use host files, network, or child
processes. It is not a sandbox: run untrusted documents in isolated workers
with CPU, memory, wall-clock, and filesystem limits. The optional full engine
stages files and can fetch bundle content. Use `engine="fast"` when that fallback
is not permitted. MCP output-root checks are not a substitute for restricted
permissions, and files inside the root can be overwritten.
