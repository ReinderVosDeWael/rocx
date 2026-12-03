# AI-first DOCX web editor

## Product and boundaries

Build a browser workspace where people can open, create, edit, and export
DOCX, and ask AI to make reviewable edits grounded in selected company data.
The core loop is **open → ask → inspect changes and sources → accept or
reject → export**. Human edits use the same document history. AI jobs
outlive the browser tab but never write to an active document or a linked
external source on their own.

DOCX is the stored and exported format, not an interchange from HTML.
“Full” describes the product workflow, not universal Word fidelity. Publish
separate compatibility lists for viewing, editing, and lossless preservation,
per feature and story. On import, identify unsupported areas: preserve them,
permit only provably disjoint edits, and warn when pagination cannot be
trusted. If a trustworthy page view cannot be produced, show structured
read-only inspection and offer original download; never substitute a plausible
but incomplete page silently. Reject unsafe packages; preservation is not a
promise to open arbitrary input. Start with transitional DOCX; reject
encrypted or macro-enabled packages, keep signed originals read-only, and
never execute embedded objects or fetch document-supplied network resources.

Pilot one role-based workspace and a practical body-text profile: document
creation, browse/upload/open, paged view where qualified, keyboard/IME and
selection, replace/insert/delete, version restore and DOCX download. Expand
in discrete gates to formatted runs, paragraph and style tools, tables,
images, links, stories, notes, and review controls. Treat collaborative
real-time cursors, Word Online coauthoring, upstream writeback, arbitrary SQL,
scheduled agents, and live data-linked fields as separate decisions. A
review-only pilot is cheaper if editable layout misses its admission gate;
do not adopt another editor that silently rewrites DOCX or implies coauthoring.

## Component boundaries

| Component | Responsibility |
| --- | --- |
| Browser | Semantic document and review UI; non-authoritative page layout in an isolated Wasm worker; local draft, accessible input and copy. No provider or connector secrets. |
| Web service | Tenant membership and permissions, revision history, upload/download, typed edit requests, approvals, job status and audit. Start with one deployable service plus an isolated worker deployment, not a service per connector. |
| Native rocx adapter | Inspect snapshots and validate and encode preview edits inside an isolated document worker. Call Rust in-process there. Reuse the [MCP behavior](MCP-PLAN.md), not stdio or a hosted file-path API. |
| Layout | Use the [shared Rust engine and experimental Wasm projection](LAYOUT-PLAN.md) for qualified features. Keep product identity, permissions and jobs out of the engine. Bind hit maps to a revision and an explicit font profile. |
| Storage | PostgreSQL for tenants, immutable revision metadata, ACLs, audit and a durable leased job queue; private object storage for originals, revisions and previews. Deliver protected bytes through authorization-mediated endpoints, not browser bearer links. Add a broker only if measured load warrants it. |
| Workers | Use typed IPC to a networkless document process for all **authoritative** import, inspection, anchor reconstruction, edit, encoding and any server rendering. Give it only bounded input/output and scratch storage, no ambient credentials or host paths; terminate on resource limits. Connector and model workers have separate, destination-limited egress and no commit authority. |

Classify unsupported content explicitly. Pin parser, renderer, model,
connector and operation-schema versions for diagnostics and reproduction.
Do not port Open XML editing into TypeScript; use semantic HTML for source
reading order, controls, focus, and copy, not to reconstruct saved DOCX.
For the pilot, the browser may reparse the exact authorized revision bytes
only after native import admits the package. Give the Wasm worker bytes and
the pinned font profile, not document-supplied URLs. Bound and terminate
that worker independently. Its layout and draft data are never proof of
server-side validation; if browser layout cannot qualify, use the bounded
server inspection fallback. Do not introduce a separate layout wire format
unless admission or client resource measurements justify it.

## Human editing contract

The [current working draft](LAYOUT-PLAN.md#working-text-first-slice-98)
supports one eligible plain paragraph, not a general editor. Pilot one
editable plain body paragraph per draft, with same-paragraph selection and
single-line insert, replace, delete and paste. Reject Enter, multiline paste,
paragraph splits/merges and cross-paragraph edits visibly; keep navigation and
copy available. Undo/redo operates within the current uncommitted draft,
including each committed IME operation as one step; version restore is explicit.

Collapse draft-local undo/IME operations into one typed base-relative
replacement in the original paragraph; the server validates its range and
uses head compare-and-swap. Bind each save request ID to tenant, actor,
document, base and payload digest; a mismatched retry is an error. Never
commit during IME preedit. Show unsaved, saving,
saved or conflicted, with “saved” only after server acknowledgement.
Resolve a lost acknowledgement by looking up the request ID. Keep the draft
on failures and show retry or copy; never overwrite a concurrent save.
Tenant policy may allow browser recovery scoped to the signed-in user
across reloads; if disabled, warn before leaving unsaved work and promise
no reload recovery. Do not store fetched evidence in the draft cache.
Require save or explicit discard before starting or accepting AI on that
document; an unsaved draft in a different tab keeps its base and conflicts
on save if the head moves.

## Versions, edits, and asynchronous jobs

1. **Open.** A document has an opaque ID and mutable head, and revisions have
   an ID, parent, immutable byte digest and operation metadata. Persist the
   upload and its original digest before editing. Issue targets scoped to the
   tenant/document/revision, typed operation, and original region. On a
   worker restart reconstruct targets against the stored bytes and verify
   their binding; never use a browser offset or a live Rust handle as a
   persistent database key.
2. **Request.** Record the base revision, selected regions, allowed edit
   kinds, instructions, explicitly selected source bindings and budgets.
   Queue with a tenant-scoped idempotency key and record actor and policy
   versions. Return a job ID promptly. Reauthorize at execution, retrieval,
   preview access and acceptance; permissions at submission are not a lease.
3. **Ground and propose.** Retrieve just the authorized context; send it as
   untrusted data. Ask the model for typed operations against issued targets,
   plus optional citations to actual returned source IDs. Validate schema,
   target kind, access and budgets. Reject or ask for revision on invalid
   operations; never run model-generated XML, code, SQL, URLs, or tool calls.
   Validate and apply the whole batch to the immutable base in rocx; retain
   its exact bytes and derived change report. Distinguish model explanation
   from the deterministic diff.
4. **Review.** Show base revision, changes in document order, affected
   stories, unsupported regions, and citation labels with source version and
   freshness. The user can reject, or accept the exact preview atomically.
   For a subset, build a new preview against the same base and require
   review again; block subsets with broken dependencies. A preview ID is an
   expiring locator, not a credential. Access requires the same authorized
   actor, base revision and selected output digest.
5. **Commit.** Compare-and-swap the head against the base in the same
   transaction that records acceptance. A stale proposal cannot overwrite
   human edits. Initially show the conflict and rerun against the new head;
   no fuzzy anchoring or silent rebasing. Reopen the committed bytes after
   accept. Export original or selected revision bytes exactly; restore
   creates a new revision referencing the selected bytes without replay.
   A no-op returns the base bytes without a new revision. A failed edit
   creates neither a revision nor a partial write.

Job states: `queued → running → ready_for_review`, or `failed`, `canceled`,
`expired`, or `stale`. An accepted or rejected proposal gets its own terminal
decision. Lease plus fencing prevents a stale worker from completing a
retried job; persist transitions before sending events. Clients reconnect by
cursor using server-sent events with a polling fallback. Cancellation cancels
review eligibility even if a provider call cannot be interrupted. Accept,
reject, cancel, expiry and local permission changes arbitrate in one
transaction using proposal state and current ACL/grant-policy epochs. The
first valid transition wins; later cancellation of an accepted proposal
reports its revision, and an authorized duplicate accept returns the
original result. Late worker completion cannot reopen a terminal job.
Revalidate external grants and evidence during acceptance; record the
receipt. External revocation after that check cannot be atomic with the
local commit; do not claim it is. Retry
transient failures with bounded backoff; deduplicate results and acceptance,
not provider charges. Checkpoint or discard partial work; cap attempts,
concurrency, latency, input/output tokens and retrieval per tenant. Record
typed failure reasons without logging payloads. Start with independent
proposals and optimistic human saves; add collaborative merging only after
demonstrating anchor safety and a useful conflict rate.

## Identity and connectors

Use enterprise OIDC sign-in with an initial Microsoft Entra tenant and
authorization-code flow with PKCE. Bind users to issuer and immutable
subject, not email. Use revocable server-side sessions, secure cookies, and
CSRF protection. Verify issuer, audience, nonce and state. Provision via
admin-invited membership first; add SCIM and SAML only for a demonstrated
customer requirement. Enforce tenant and document ACLs on API, workers and
downloads. Readers view/export if allowed; editors edit and approve their
own proposals; tenant admins manage membership and policy without gaining
document rights. Service roles do not imply access. Keep sign-in tokens
and data-connector grants distinct. Tenant admins can turn AI/connectors
off, revoke sessions/grants, and set model, egress and retention policy.

Start with versioned, read-only connectors:

| Source | Pilot contract |
| --- | --- |
| PostgreSQL | Pilot **shared datasets only**: every user granted a binding may read every row and column returned by its approved queries. Admin explicitly attests that audience, registers a TLS endpoint and a non-owner read-only identity restricted to approved views, and owns query definitions. Validate user parameters and bind authorization inputs on the server. No model SQL or per-user entitlements through a shared identity. Bound rows, bytes and time; deny missing mappings. Verify effective privileges, including [row-policy behavior](https://www.postgresql.org/docs/current/ddl-rowsecurity.html), before adding restricted datasets. SQL Server is the next adapter candidate. |
| Microsoft Graph | Validate exact [delegated scopes](https://learn.microsoft.com/en-us/graph/api/driveitem-get-content?view=graph-rest-1.0) and picker behavior with a real Entra test tenant and both OneDrive and SharePoint. Selection limits app behavior; it does not narrow OAuth scope. Bind picks to tenant, principal, drive/item and version. Fetch versioned content where available; otherwise verify metadata before/after and retry or reject drift. Keep preauthenticated download URLs inside the connector. No tenant-wide indexing, application-wide grants, mail/calendar access or writeback. |

Use a shared connector contract for discovery, versioned fetch, authorization,
timeout, revocation and provenance. Store credentials encrypted and resolve
references in workers only. Require explicit admin setup and approved
destinations; isolate connector egress, including private database routes,
from metadata endpoints and unrelated tenant networks. Limit retrieval to
user-selected records and fields with a binding ACL. Use no
cross-tenant caches; omit bulk indexing until deletion, freshness and
permission reconciliation are verified. Record source IDs, versions,
timestamps and hashes, not raw data in audit logs. A source receipt binds
identity, source version or query version and result fingerprint, retrieval
time and payload hash. At review and acceptance recheck access and freshness
against the original bindings (rerun the bounded deterministic database
query to compare its result fingerprint). Changed evidence requires
regeneration; deleted or unverifiable evidence blocks review and acceptance.
Distinguish reconsent/conditional access from throttling; never fall back
to a service identity. Captured receipts are not reusable grants.

## Trust, operations, and governance

- Treat DOCX, external records and prompts as untrusted. Apply ZIP/XML and
  image limits before parse, deny content-triggered network access, sanitize
  UI rendering, and strictly validate outputs before commit. Run import and
  render with memory, CPU and wall-clock budgets. Test packaged content,
  generated text and URLs both on browser and server boundaries.
- Define a tenant's data classification, model provider/region, allowed
  sources, maximum retention, and model routing before enabling AI. Use only
  approved providers with contractual retention/training terms; default to
  no model training. Do not put raw prompts, source rows, document bytes,
  tokens, or connector secrets in ordinary telemetry.
- Revocation blocks future fetches, events, approval and retrieval, and
  clears cooperative clients. Use `no-store` for protected responses;
  previously delivered bytes (even an uncommitted preview) cannot be recalled.
  Check local grants at protected requests and before each streamed status
  event; disconnect on invalidation and never include evidence in events.
  Check external permissions at protected retrieval, review, and acceptance
  and fail closed on unavailable verification. Cancel further model calls
  when authorization changes and suppress late results; already-dispatched
  calls or delivered bytes cannot be recalled.
- Carry source restrictions through human edits, restores, and later AI
  proposals; the pilot has no automatic declassification. A derived
  revision adds any new lineage to what it inherits. On sharing, retrieval
  and export, check each recipient's own document rights and current
  source entitlement (the recipient's delegated identity for Graph, the
  recipient's binding ACL for PostgreSQL). Do not inherit the original
  editor's entitlement. Block delivery when any binding no longer permits
  the destination or its export.
- Audit actor, tenant, revision/digest, operation, grant and source IDs,
  provider/model, decision, times and error class. Use append-only audit with
  separate access; log sensitive fields only in opt-in, time-limited support
  artifacts. Define independent lifecycle rules for documents, revisions,
  previews, job inputs and backups. Exercise tenant export and deletion.
- Instrument upload/open latency, layout coverage, stale-result rate, queue
  depth and age, job cost, import failures, provider retries and edit
  acceptance. Use deploy feature flags with connector and model kill switches,
  backup/restore drills, migration rollback and queue replay on staging.

## Delivery gates

| Stage | Ship only after |
| --- | --- |
| 0. Contract and corpus | Name pilot users and representative tasks (e.g., recurring report and account brief); pin authored, Word, Writer and package-limit fixtures with provenance and expected behavior. Validate the workflow in a mock, measure the layout baseline and run Graph grant and package-worker spikes. Record per-stage executable test commands, fixtures, supported clients/AT, thresholds, and required retained evidence before implementation review. Missing clients, fixtures or tenants are explicit blockers. |
| 1. Private document workspace | Exercise SSO, tenant isolation, real keyboard and OS IME, lost save acknowledgement, reload, two-tab conflicts, restore and exact exports. Target WCAG 2.2 AA for pilot workflows; verify keyboard-only use, accessible fallback, semantic order, focus, non-color-only diff, and announced save/job errors. Independently validate OOXML/OPC, app readback, unchanged payloads and opaque markup **within** modified parts. |
| 2. AI proposals without connectors | One asynchronous writer against user-selected document text; deterministic diffs and explicit accept/reject. Exercise cancel/revoke ordering, worker death/retry, duplicate acceptance, stale head and exact preview/export agreement. |
| 3. Grounded pilot | Enable PostgreSQL and delegated Graph behind tenant flags. Real test tenant plus representative databases: consent, restricted rows, minimum grants, throttling, stale sources, revocation during execution/review, and adversarial source content. Verify evidence links, deletion and cost limits end to end. |
| 4. Expand DOCX and enterprise coverage | Ship separately by authoring, editing, renderer and preservation profiles. Add enterprise provisioning/adapters and collaboration only where measured demand justifies them. Re-run authored corpus, application fidelity and browser accessibility gates per supported profile. |

Proposed pilot gates, to freeze at Stage 0 before collecting acceptance
results: a 10 MB upload cap; at least 90% paged-view admission (inspection
fallback does not count) and 80% completion of a preassigned body edit and
export, both out of a named ≥30-document corpus; at least 8 of 10 unaided
user open-to-export tasks completed. On a named browser, device and network: p95 first usable
view ≤3 s for 20 pages, key-to-visible ≤100 ms on qualified displayed input,
job acknowledgement ≤500 ms at 10 simultaneous sessions, and peak browser
memory ≤512 MiB above an isolated blank baseline for the named workload.
Use an initial p95 model/connector spend ceiling of $0.25 per logical job,
counting every billed attempt and including failed-only jobs. Also report
total spend divided by successful proposals, failure rate, provider time
and memory measurement method. Require zero
silent stale writes, cross-tenant disclosures or mismatched accepted bytes
in acceptance tests. Headless DOM timing is not physical display evidence;
generation SLA is a later decision.
