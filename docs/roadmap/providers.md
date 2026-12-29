# Signed notifications and payment workflows

[Roadmap and assignment rules](../roadmap.md) · [Local delivery](delivery.md) ·
[Independent owners](independent.md)

[Go paths and ADRs](../roadmap.md#go-reference) use the pinned revision.
Short paths start at `internal/platform/`. Paths under `tests/`, `docs/`,
`examples/`, `deploy/`, `build/` and `dev/` start at the Go repository root.

## W8 Signed notifications

**Promise.** A verified event can be safely accepted while its effect is
still pending. A provider retry, a conflicting claim and a missing delivery
each require a different response. Products define the subscribed events,
minimum evidence, equivalence and authority to resolve disputes.

Start W8A alongside the storage work. W8B reuses enqueue without a sender
or subscriber. W8D and W8E can proceed independently after W8C and their
profile prerequisites. Ordinary Resend and SMTP remain usable without W8.

### W8A · T1 · signed notifications

- **After** W1E, W2B
- **Parity** Verify bounded original bytes and delivery freshness before interpreting a provider envelope. Bind trusted account, environment and subscription across signing key rotation. Keep provider event time separate.
- **Verify** Reject bad signatures and ambiguous fields. Exercise overlapping keys, missing event time and valid unselected types. Keep payloads and secrets out of telemetry.
- **Go** [`webhook/svix/svixtest/sign.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/svix/svixtest/sign.go),
  `webhook/svix/verify.go`, `webhook/stripe/verify.go`, `webhook/resendhook/config.go`,
  `webhook/resendhook/recipient.go`, `webhook/resendhook/verify.go`,
  `docs/decisions/004-contracts.md`
- **Tests** [`webhook/svix/verify_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/svix/verify_test.go),
  `webhook/stripe/verify_test.go`, `webhook/resendhook/classification_test.go`,
  `webhook/resendhook/recipient_test.go`, `webhook/resendhook/verify_test.go`

### W8B · T2 · transactional intake

- **After** W8A, W4B, W4D
- **Parity** Match one exact signed path and independent credentials. Commit minimal versioned receipt and job before 200. Preserve identity on equivalent replay. Save conflicting variants and block pending effects. Keep direct verified intake available.
- **Verify** Ignore verified unselected types without SQL. Refuse incompatible projections retriably. Race duplicates and conflicts, lose the reply and inspect one job. A Bearer token alone cannot authorize intake.
- **Go** [`webhook/ingest/http.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/ingest/http.go),
  `webhook/ingest/schema.sql`, `webhook/ingest/schema/access.go`,
  `webhook/ingest/schema/recovery.go`, `webhook/ingest/register.go`
- **Tests** [`webhook/ingest/http_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/ingest/http_test.go),
  `webhook/ingest/schema/access_test.go`, `bearerapi/signed_test.go`,
  `tests/integration/webhook/http_test.go`, `tests/adoption/webhook_test.go`

### W8C · T2 · receipt execution

- **After** W8B, W4K
- **Parity** Fetch external evidence before locking the receipt. Verify job binding and current attempt. Commit effect, receipt decision, required publication and completion together. Persist progress or hold for unresolved facts.
- **Verify** Race a new conflict with execution. Rescue the attempt and deny stale finalization. Roll back a failed effect and inspect the last attempt. Two event IDs can share one product fact.
- **Go** [`webhook/ingest/attempt.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/ingest/attempt.go)
- **Tests** [`webhook/ingest/attempt_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/ingest/attempt_test.go),
  `tests/integration/webhook/attempt_test.go`, `tests/integration/webhook/delivery_test.go`

### W8D · T2 · review and missing notices

- **After** W8C
- **Parity** Separate review of accepted variants from gaps in delivery. Authorize and audit retry, resume or closure transactionally. Workers alone settle. Require known history continuity before requesting provider replay.
- **Verify** Race two operators, reject active work and lose a review reply. Retry pending work, resume or close blocked work and close only reviewed conflicts on completed receipts. Stop replay on divergent restore history.
- **Go** [`webhook/ingest/redrive.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/ingest/redrive.go),
  `webhook/ingest/redrive.sql`, `webhook/ingest/gap.go`, `docs/operations/webhook-redrive.md`,
  `docs/operations/webhook-gaps.md`, `deploy/sql/webhook.sql`
- **Tests** [`webhook/ingest/gap_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/ingest/gap_test.go),
  `tests/integration/webhook/redrive_test.go`

### W8E · T2 · tracked Resend delivery

- **After** W8C, W5D, W3G
- **Parity** Add the signed endpoint, two queues and restricted status view for a single recipient. Persist request evidence and authorized attempt before send. Start the deduplication window at first authorization. Bind the verified source, tag and recipient.
- **Verify** Race acceptance reply against signed sent and delivered events in either order. Deny operator access to private comparison evidence. Preserve a hold alongside confirmed delivery. A late reply cannot erase delivery or authorize resend. Roll back a first-delivery action and redeliver once.
- **Go** [`webhook/resendpost/post.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/resendpost/post.go),
  `resenddelivery/attempt.go`, `resenddelivery/facts.go`,
  `resenddelivery/schema/privileges/privileges.go`, `resenddelivery/schema/schema.go`,
  `resenddelivery/schema/schema.sql`, `resenddelivery/schema/status.sql`,
  `resenddelivery/send.go`, `resenddelivery/worker.go`, `docs/operations/resend-delivery.md`
- **Tests** [`webhook/resendpost/post_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/webhook/resendpost/post_test.go),
  `resenddelivery/facts_test.go`, `resenddelivery/schema/privileges/privileges_test.go`,
  `resenddelivery/schema/schema_test.go`, `tests/adoption/resend_delivery_test.go`

### W8F · Integration · notification recovery

- **After** W8D, W8E
- **Parity** Preserve comparison keys, source, receipt variants, attempts and open holds across upgrades and restores. Keep verification and send privileges separate.
- **Verify** Rehearse migration from ordinary sending, missing notices, provider replay, inaccessible history and independent restore. A missing event cannot authorize resubmission.
- **Go** [`docs/operations/restore.md`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/operations/restore.md),
  `deploy/sql/resend_gaps.sql`
- **Tests** [`tests/integration/invitations/integration/webhook_restore_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/invitations/integration/webhook_restore_test.go),
  `tests/integration/invitations/integration/webhook_redrive_test.go`

## W9 Payment workflows

**Promise.** A committed acceptance leaves one identifiable obligation.
An inquiry can never initiate a charge. An accepted payment request, a
confirmed provider result and a published settlement are separate facts.

The generic executor supports a single charge per reservation. Products
supply eligibility, price, currency, release rules and consequences.
Keep local settlement independent of messaging. W9D adds event settlement.
W9E can proceed with W5G alone. W9F and W9G add the multistage Stripe
test profile. Use controlled endpoints and disposable databases. Record
authorized sandbox evidence separately. Live charging, refunds and
subscription policy are outside the Go profile.

### W9A · T1 · payment state and schema

- **After** W4D
- **Parity** Choose one local or event mode per database. Preserve immutable payment terms, reservation uniqueness, decision history and separate privileges. Keep Stripe and publication migrations selectable.
- **Verify** Mismatch migrator and worker profiles. Reject mode drift before intake and excess worker rights on the amount column even on a no-op migration. Verify both histories and prove a local process needs no broker or Stripe credentials.
- **Go** [`paymentstate/current.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/paymentstate/current.go),
  `paymentstate/state.go`, `paymentstate/stripe.go`, `paymentschema/migrations.go`,
  `paymentschema/migrations/00001_river.sql`, `paymentschema/migrations/00013_retain_jobs.sql`,
  `paymentschema/publications.sql`, `paymentschema/stripe_migrations.go`,
  `paymentschema/verify.sql`, `paymentschema/profiles/events/00005_events.sql`,
  `paymentschema/profiles/events/00012_publications.sql`,
  `paymentschema/profiles/events/00015_job_attempt_guard.sql`,
  `paymentschema/profiles/local/00004_local.sql`,
  `paymentschema/profiles/stripe/00010_webhooks.sql`,
  `paymentschema/profiles/stripe/00011_webhook_recovery.sql`,
  `paymentschema/profiles/stripe/00014_webhook_role.sql`,
  `paymentschema/profiles/stripebase/00008_stripe_intents.sql`,
  `paymentschema/profiles/stripebase/00009_stripe_execution.sql`
- **Tests** [`paymentstate/current_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/paymentstate/current_test.go),
  `paymentschema/migrations_test.go`, `tests/integration/payments/integration/mode_test.go`

### W9B · T2 · payment acceptance

- **After** W9A, W4F
- **Parity** Authorize before comparison. Recheck ownership and price under lock. Commit the winning receipt, payment, dispatch deadline and job together. Keep provider credentials and private payment inputs outside public results.
- **Verify** Race different keys for one reservation, change the price and drop the commit reply. Preserve original terms and deadline on replay. No provider call inside SQL.
- **Go** [`paymentjob/accept.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/paymentjob/accept.go),
  `paymentjob/access.go`, `paymentjob/enqueue.go`, `paymentjob/producer.go`
- **Tests** [`paymentjob/accept_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/paymentjob/accept_test.go),
  `paymentjob/enqueue_test.go`, `tests/integration/payments/integration/receipt_test.go`

### W9C · T2 · execution and reconciliation

- **After** W9B, W4I, W4K
- **Parity** Persist dispatch authorization before the generic executor may submit once. Retries inquire under the original reference. Validate identity, amount and currency. Apply one settlement plan across replies, polling, review and notices.
- **Verify** Crash after authorization and before reply. Missing or incomplete evidence keeps the obligation open. Race direct and periodic results. Require one terminal fact and local consequences.
- **Go** [`paymentworker/access.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/paymentworker/access.go),
  `paymentworker/command.go`, `paymentworker/decision.go`, `paymentworker/fact.go`,
  `paymentworker/gateway.go`, `paymentworker/publication.go`, `paymentworker/reconcile.go`,
  `paymentworker/registry.go`, `paymentworker/settlement.go`, `paymentworker/worker.go`,
  `paymentworker/write.go`, `deploy/sql/payments_saga.sql`
- **Tests** [`paymentworker/worker_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/paymentworker/worker_test.go),
  `tests/integration/payments/integration/decision_test.go`,
  `tests/integration/payments/integration/reconcile_test.go`

### W9D · T2 · settlement events

- **After** W9C, W6K
- **Parity** In event mode commit settlement and publication together. Match stream, digest, job and business evidence before publishing. Retain reconciliation on every eligible maintenance leader.
- **Verify** Lose the broker reply and replay the original publication. Roll back a failed enqueue. Confirm a relay requires no provider key and a local executor imports no broker.
- **Go** [`paymentrelay/relay.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/paymentrelay/relay.go)
- **Tests** [`paymentrelay/relay_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/paymentrelay/relay_test.go),
  `tests/integration/payments/integration/relay_runner_test.go`,
  `tests/integration/payments/integration/relay_readiness_test.go`

### W9E · T1 · Stripe test adapter

- **After** W5G
- **Parity** Bind a single approved test account and bounded provider client. Distinguish creation, confirmation and read-only inquiry. Check provider terms and identity before accepting evidence.
- **Verify** Use controlled responses for wrong account, wrong terms, deadline and lost reply. Separate sandbox evidence from local fixtures. Reject live configuration.
- **Go** [`stripeclient/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/stripeclient/client.go),
  `docs/operations/stripe-test.md`
- **Tests** [`stripeclient/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/stripeclient/client_test.go),
  `tests/integration/payments/integration/stripe_key_config_test.go`

### W9F · T2 · Stripe test execution

- **After** W9C, W9E
- **Parity** Use distinct stable creation and confirmation identities. Persist intent binding before confirmation. Retry only an eligible unconfirmed creation inside its horizon. After confirmation authorization allow inquiry only.
- **Verify** Interrupt both stages. Distinguish pre-dispatch expiry from an uncertain prior creation. Check read-only recovery, overlapping leadership and review when evidence is absent.
- **Go** [`stripepay/command.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/stripepay/command.go),
  `stripepay/binding.go`, `stripepay/dispatch.go`, `stripepay/outgoing.go`,
  `stripepay/reader.go`, `stripepay/reconcile.go`, `stripepay/registry.go`,
  `stripepay/maintenance/registry.go`
- **Tests** [`stripepay/registry_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/stripepay/registry_test.go),
  `stripepay/maintenance/registry_test.go`,
  `tests/integration/payments/integration/stripe_execution_test.go`

### W9G · T2 · Stripe test notices

- **After** W9F, W8D
- **Parity** Isolate signed HTTPS receiver, webhook role and notice worker. Bind only supported thin events. Query the original intent with read-only authority. Recheck local terms under lock via the same settlement path.
- **Verify** Race notice, poll and direct result. Deny unauthorized receipt projection reads. Block mismatches, inspect gaps by original payment and prevent inquiry from charging or fabricating a webhook receipt.
- **Go** [`stripepay/receiver/receiver.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/stripepay/receiver/receiver.go),
  `stripepay/receiver/server.go`, `stripepay/recovery/gap.go`, `stripenotice/registry.go`,
  `stripenotice/worker.go`
- **Tests** [`stripepay/receiver/receiver_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/stripepay/receiver/receiver_test.go),
  `stripepay/receiver/server_test.go`, `stripepay/recovery/gap_test.go`,
  `stripenotice/worker_test.go`, `tests/integration/payments/integration/webhook_race_test.go`,
  `tests/integration/payments/integration/gaps_test.go`

### W9H · Integration · payment rollout and recovery

- **After** W9G, W9D
- **Parity** Check local and event profiles independently with preserved execution, notice and reconciliation kinds. Keep account, history and release mode fixed during recovery.
- **Verify** Restore after publication or a missing callback. Compare decision, publication and consumer evidence. Verify worker and relay rights, old-leader exclusion and forward repair. No live charges.
- **Go** [`striperelay/relay.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/striperelay/relay.go)
- **Tests** [`striperelay/relay_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/striperelay/relay_test.go),
  `tests/integration/payments/integration/stripe_leaders_test.go`,
  `tests/integration/payments/integration/stripe_release_test.go`,
  `tests/integration/payments/integration/webhook_restore_test.go`

**Handoff.** Ship the selected schema plan, recovery procedures and
read-only diagnostics with each profile. Keep operator review separate
from worker execution. Product teams own decisions about ambiguous
obligations and external release. Validate with test consumers, leaving
product applications for the subsequent adoption trial.
