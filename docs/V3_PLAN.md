# Engineering baseline and gates

Working branch orbit/v3-native from 02ccdc7. Local master was clean at acfaceb. Only REQUIREMENTS.md changed upstream. The baseline was recorded before the v3 merge. See V3_MATRIX.md for ID ownership, historical checks and current gaps. Existing console, editor, synthetic Windows tests and windows-lab.mjs were reviewed. The older scripted visual loop stops after one input. The local reader checks only visible names. Both depend on selection after submission. Neither establishes bar acceptance.

| Step | Implementation and acceptance decision |
|---|---|
| G0 | Rebuild locked offline, format, lint, run debug and release suites before changing Rust. Reconcile against v2-core-result. Keep interactive and paid tests excluded from default execution. |
| M1 | Split native Setup and bar from Diagnostics, reuse the same coordinator, emergency listener, credentials, preview and worker messages. Serialize teardown and reconfiguration. Exercise UX-21/22/26 on Windows. |
| M2 · G1 | Capture original foreground identity, route final commands, keep typed proposals behind core_live. Bind a short-lived exact edit to an initially blank control, read back each step, cancel on change. Test the release through visible controls and independent Win32 reads. Exercise W-FLOW-01/04/05/06 and negative cases separately. |
| M3 · G2 | Use existing service protocols and capability registry. Check exact target, text and optional streaming, PNG and schema in a worker. Separate synthetic and real data approvals. Live trials require authorization. |
| M4 · G3 | Route staged whisper finals after confirmed cleanup. Expose partials, interruption, scoped sampling, masks and cues. Separate device tests from simulated ones. |
| M5 · G4/G5 | Expand UIA, follow-ups and failure coverage. Record actual display topology, timing, physical takeover, trial prerequisites and unavailable environments. |
| M6 · G6 | Run locked verification again, inventory dependencies and audit logs. Document bilingual setup, evidence boundaries, compatibility and outstanding release decisions. Withhold distribution. |

Only the UI pump owns the native views. Workers use the coordinator and existing policy entries. Keep the specialized Display runtime behind its additional ledger. Retain the v2 tests, avoid duplicate dispatch paths and never infer control permission from a model, UI state, chosen provider or past job.
