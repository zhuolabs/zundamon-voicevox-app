# Roadmap

- [x] Record revised architecture and v2 complete-schedule interchange contract.
- [x] Initial voice model, persistence, editing UI and batch export code (unverified).
- [ ] Implement alarm model, validation, v1 project migration and complete pack export.
- [ ] Integrate schedule editor, weekday-specific voice overrides, voice reference protection and Voice Clock Studio branding.
- [ ] Test weekday fallback, inactive days, invalid override references and next-occurrence voice resolution.
- [ ] Improve unsaved-edit protection, normal save and synthesis settings.
- [ ] Verify Windows CI, unit tests, actual GPU synthesis and manual UI.
- [ ] Develop read-only Android Voice Clock separately.

Completion requires creation of voices and schedules, persistence/reopen, individual preview and export of a complete validated pack. CI alone cannot establish manual audio/UI behavior. Previous voice-only implementation is superseded by the v2 design.
