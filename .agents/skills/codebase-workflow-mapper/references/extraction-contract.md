# Extraction contract

## Objective

Recover what exists, where it exists, what calls it, what it calls, what it reads or writes, which external boundary it crosses, which tests reference it, and where static tracing stops.

## Repository pass

Build a compact repository profile before tracing workflows:

- runtime and package manifests;
- source roots and workspace packages;
- application, API, worker, CLI, event, scheduled-job, and migration entry points;
- routing, persistence, authentication, queue, event, and external-service frameworks;
- test roots and test configuration;
- ignored generated, fixture, vendor, build, cache, and dependency directories.

Use fast textual search first. Add AST, compiler, language-server, framework, or database-schema tooling when it materially improves symbol resolution. Never require the application to run merely to create the static map.

## Workflow discovery

A workflow needs a concrete trigger and at least one subsequent operation. Valid triggers include UI events, page lifecycle, HTTP/RPC/GraphQL/WebSocket entry points, CLI commands, queue/topic/event consumers, scheduled tasks, and database migrations.

Name workflows by observable behavior, such as “Submit order” or “Process webhook,” not by folder name. Merge duplicate entry points only when they converge on the same execution path. Keep materially different success paths separate.

For a repository whose entry-point surface is too large for quick review, inventory the full surface first, then map a representative subset of five to eight workflows. Select the subset across distinct trigger and boundary types rather than choosing only the easiest routes. State the discovered entry-point counts and label the visualization as a mapped subset; never let a workflow count imply complete repository coverage.

## Operation boundaries

An operation is a meaningful execution step, not every syntax node. Create an operation when code validates or transforms a payload; performs authorization; coordinates calls; reads or writes persistent data; crosses an external boundary; changes state that advances the workflow; or handles a meaningful branch, retry, timeout, or failure exit.

Record the containing function, method, hook, class, route handler, component, query, policy, or command as its implementation symbol. Small helpers remain dependencies rather than primary operations unless they materially change execution.

## Relationship vocabulary

Use only these Phase 1 edge types:

- `CALLS`: direct function or method invocation.
- `RENDERS`: component renders another component.
- `TRIGGERS`: event, callback, effect, scheduler, or state transition starts execution.
- `HANDLES_REQUEST`: route or handler accepts an incoming request.
- `READS`: reads a table, file, cache, state store, or durable object.
- `WRITES`: creates, updates, or deletes persistent/state data.
- `SENDS_TO`: sends an API call, message, event, stream, or command.
- `RECEIVES_FROM`: consumes an external response, message, event, or stream.
- `UPDATES_STATE`: changes client/application state that affects subsequent execution.
- `TESTS`: test directly exercises or asserts a symbol or route.
- `AUTHORIZED_BY`: middleware, permission logic, ownership checks, policy, or RLS constrains execution.

Do not collapse async triggers into `CALLS`. Do not represent a table, external API, test, or component as if it were a function.

## Branches and exits

Capture validation rejection, authentication/authorization failure, not-found/conflict paths, timeout/retry exhaustion, malformed response, transport/database failure, rollback, and implemented cancellation. Attach a branch to the operation that produces it when known.

## Authorization chain

Trace credential/session acquisition, propagation, verification, identity/membership/role resolution, application ownership checks, database policy/RLS/grants, and privileged service operations separately. Never infer database isolation solely from a filtered application query, or application authorization solely from RLS text.

## Data and tests

Connect operations to concrete tables, collections, files, caches, queues, storage buckets, and external services. Phase 1 records important payload groups but not exhaustive field-level lineage.

Connect tests to the nearest exercised workflow, route, operation, or data rule. Distinguish direct test references from fixture/shared-helper usage. Missing discovered tests are gaps, not proof that no tests exist.

## Stop conditions

Stop a trace and record a precise gap when resolution depends on unavailable generated output, runtime dependency injection, reflection, opaque framework registration, external configuration, or code outside the repository.
