# Mục lục và quy tắc sử dụng tài liệu

**ADR 057 / implementation ADR 056 (V9).** Tài liệu hiện hành và lịch sử được phân loại; báo cáo cũ giữ nguyên để tránh thay evidence. `README.md` và `IMPLEMENTATION_STATUS.md` là nguồn status; report cũ không được dùng làm current execution receipt. Một số tài liệu thiết kế có phần lịch sử hoặc target; đọc banner ADR 057 trước.

## Bàn giao mới

- [PROJECT_HANDOVER](PROJECT_HANDOVER.md): tiến độ, 16 tiêu chí, critical path và runbook.
- [ARCHITECTURE_HANDOVER](ARCHITECTURE_HANDOVER.md): code-grounded as-is, findings, proposed transaction and future architecture.
- [RESEARCH_REFRESH_2026-11-30](RESEARCH_REFRESH_2026-11-30.md): đối chiếu nguồn chính thức và build-vs-reuse.

## Inventory tài liệu baseline

| Tài liệu | Phân loại | Xử lý |
|---|---|---|
| [.github/pull_request_template.md](../.github/pull_request_template.md) | living / normative | retained; current scope indexed |
| [AGENTS.md](../AGENTS.md) | living / normative | retained; current scope indexed |
| [CLAUDE.md](../CLAUDE.md) | living / normative | retained; current scope indexed |
| [IMPLEMENTATION_STATUS.md](../IMPLEMENTATION_STATUS.md) | living / normative | updated; original bytes preserved |
| [README.md](../README.md) | living / normative | updated; original bytes preserved |
| [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) | living / normative | retained; current scope indexed |
| [docs/ADR.md](ADR.md) | living / normative | updated; original bytes preserved |
| [docs/ARCHITECTURE.md](ARCHITECTURE.md) | living / normative | updated; original bytes preserved |
| [docs/ARCHITECTURE_CONTINUATION_REPORT.md](ARCHITECTURE_CONTINUATION_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ARCHITECTURE_EXCELLENCE_REPORT.md](ARCHITECTURE_EXCELLENCE_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ARCHITECTURE_FOUNDATION_RECOVERY_REPORT.md](ARCHITECTURE_FOUNDATION_RECOVERY_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ARCHITECTURE_FOUNDATION_REFACTOR_NEXT_REPORT.md](ARCHITECTURE_FOUNDATION_REFACTOR_NEXT_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ARCHITECTURE_JOURNAL_PROOF_REPORT.md](ARCHITECTURE_JOURNAL_PROOF_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ARCHITECTURE_NATIVE_EVIDENCE_REPORT.md](ARCHITECTURE_NATIVE_EVIDENCE_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ARCHITECTURE_REFACTOR_REPORT.md](ARCHITECTURE_REFACTOR_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ARCHITECTURE_RUBRIC.md](ARCHITECTURE_RUBRIC.md) | living / normative | retained; current scope indexed |
| [docs/ARCHITECTURE_SNAPSHOT_VERIFIER_REPORT.md](ARCHITECTURE_SNAPSHOT_VERIFIER_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ARCHITECTURE_STRENGTHENING_REPORT.md](ARCHITECTURE_STRENGTHENING_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/DEPENDENCY_GOVERNANCE.md](DEPENDENCY_GOVERNANCE.md) | living / normative | updated; original bytes preserved |
| [docs/ENGINEERING_PRINCIPLES.md](ENGINEERING_PRINCIPLES.md) | living / normative | retained; current scope indexed |
| [docs/ENGINE_CONFORMANCE.md](ENGINE_CONFORMANCE.md) | living / normative | updated; original bytes preserved |
| [docs/ENGINE_SPEC.md](ENGINE_SPEC.md) | living / normative | updated; original bytes preserved |
| [docs/FUNCTIONAL_MVP_INTEGRATION_REPORT.md](FUNCTIONAL_MVP_INTEGRATION_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/INDEPENDENT_PRINCIPLES_AUDIT.md](INDEPENDENT_PRINCIPLES_AUDIT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/INDEPENDENT_REVIEW_REPAIR_REPORT.md](INDEPENDENT_REVIEW_REPAIR_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/INTERFACES.md](INTERFACES.md) | living / normative | updated; original bytes preserved |
| [docs/NATIVE_E2E_IMPLEMENTATION_PLAN.md](NATIVE_E2E_IMPLEMENTATION_PLAN.md) | living / normative | retained; current scope indexed |
| [docs/NATIVE_E2E_IMPLEMENTATION_REPORT.md](NATIVE_E2E_IMPLEMENTATION_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/RELEASE_CLOSURE_REPORT.md](RELEASE_CLOSURE_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/RELEASE_CLOSURE_RUNBOOK.md](RELEASE_CLOSURE_RUNBOOK.md) | living / normative | updated; original bytes preserved |
| [docs/RESEARCH.md](RESEARCH.md) | living / normative | updated; original bytes preserved |
| [docs/ROADMAP.md](ROADMAP.md) | living / normative | updated; original bytes preserved |
| [docs/ROLE_ORCHESTRATION.md](ROLE_ORCHESTRATION.md) | living / normative | updated; original bytes preserved |
| [docs/ROLE_ORCHESTRATION_REPORT.md](ROLE_ORCHESTRATION_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/ROUND1_COMPILED_REVIEW.md](ROUND1_COMPILED_REVIEW.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/RUNTIME_INTEGRATION_REPORT.md](RUNTIME_INTEGRATION_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/S1_1_REVIEW.md](S1_1_REVIEW.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/S1_REVIEW.md](S1_REVIEW.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/SECURITY_RECOVERY.md](SECURITY_RECOVERY.md) | living / normative | updated; original bytes preserved |
| [docs/TRUSTED_SINGLE_STEP.md](TRUSTED_SINGLE_STEP.md) | living / normative | updated; original bytes preserved |
| [docs/TRUSTED_SINGLE_STEP_REPORT.md](TRUSTED_SINGLE_STEP_REPORT.md) | historical checkpoint | retained byte-for-byte as historical |
| [docs/VERIFICATION.md](VERIFICATION.md) | living / normative | updated; original bytes preserved |
| [fixtures/engines/README.md](../fixtures/engines/README.md) | living / normative | retained; current scope indexed |
| [validation/README.md](../validation/README.md) | living / normative | retained; current scope indexed |
| [validation/s1-baseline/README.md](../validation/s1-baseline/README.md) | living / normative | retained; current scope indexed |

Các báo cáo lịch sử (native v7, S1, architecture iterations, role/trusted checkpoints) có thể chứa cụm “current” theo thời điểm gốc; không sửa nội dung bằng chứng. Raw evidence `.audit/` không phải operational DB. Xem [inventory JSON](../.audit/handover-refresh/document-inventory.json) và [baseline manifest](../.audit/handover-refresh/baseline-manifest.json). Bản cũ của tài liệu được chỉnh ở `../.audit/handover-refresh/original-docs/`.

TOML examples và SDLC workflow là target specs, chưa được CLI nạp. Machine-readable plans, rubric, CI guards, SQL migrations và source không thay đổi trong đợt cập nhật docs. Không tự nới acceptance hoặc đổi toolchain.
