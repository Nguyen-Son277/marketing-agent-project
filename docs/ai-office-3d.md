# AI office 3D

The `#/van-phong` screen lazy-loads a React Three Fiber office. It renders eleven articulated humanoids with stable personal names, independent of their desks. Existing custom preset display names take precedence without database writes.

## Data flow

- Persisted `agent_messages` are the source of truth, not task status, tool calls or random timers.
- `agent.message` carries validated metadata: persisted message ID, creation timestamp, canonical sender/recipient roles, kind, nullable task ID and optional live reply correlation. Existing conversation scoping remains enforced.
- The company overview contains the latest 100 metadata-only interactions; initial history is not animated. New SSE and poll observations deduplicate by message ID.
- Live correlated replies join an existing meeting. Correlation is not persisted: replies recovered through polling are individual message illustrations, not reconstructed durable conversations. No database migration or lossless replay guarantee is introduced.
- A deterministic scheduler reserves both participants, permits independent pairs, queues at most 20 pending interactions and expires pending events after 30 seconds. Actor routes use clear aisles with side approaches to desks/chairs.
- Visits illustrate messages; their walk/talk durations do not represent actual model execution time. Offline/unknown/self exchanges never create travel.

## Display and accessibility

- Names are ordinary DOM buttons projected above smoothed actor positions, not separately mounted portal roots.
- Controlled orthographic camera supports zoom, pan, touch pinch, top-down mode and selection focus. Status filtering preserves interaction endpoints.
- Reduced-motion mode keeps people at their desks, displaying static partner lines and a text status. Rendering pauses in hidden tabs and uses demand frames for reduced motion.
- Missing/lost WebGL falls back to an accessible personnel grid. Existing task dispatch and desk detail remain HTML controls.

## Verification

```sh
pnpm run typecheck
pnpm test
pnpm run build:web
pnpm exec tsx scripts/verify-office.ts
```

The browser script opens the production bundle in an isolated Playwright context using intercepted asset/API requests. It starts no server, uses no real login, changes no real company data and simulates only test events. It checks all 11 labels, movement, 22 populated desk opens through dock/name labels (including legacy object tool records and duplicates), API retry and render-boundary recovery, dark/mobile display, reduced motion and WebGL context-loss fallback. Real API desk tools are string names; older object records are normalized client-side without exposing configuration. Three.js and its types are pinned to 0.182.0 for Fiber compatibility, with explicit percentage shadow mapping. Screenshots are written under `artifacts/office/`.

The generated web build must be deployed by the application's existing deployment process; running the smoke test does not update a live server.
