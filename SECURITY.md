# Security

This is an internal development snapshot. Treat every LAN as hostile. The current engine uses TLS 1.3, reciprocal certificate verification, bounded manifests, mandatory BLAKE3 and explicit receive approval. Discovery and public QR cards are not proof of trust. Never execute received files or overwrite by default.

Release blockers: OS-backed non-exportable keys and migration; transcript-bound pairing and transfer-specific consent; replay/duplicate-session arbitration; per-peer/global resource limits and denial-of-service tests; handle-based path confinement and Windows reparse-point protection; durable crash recovery; dependency audit/SBOM; independent review; production signing and update policy. Do not expose development listeners beyond authorized local networks, change firewall policies, or ship debug signing material.

Report suspected vulnerabilities privately to the repository owner. Do not include credentials or personal files in reports.
