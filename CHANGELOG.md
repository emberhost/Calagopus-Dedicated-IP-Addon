# Dedicated Allocation Pool — Release Notes

Calagopus port of the Blueprint **Dedicated-IP-Blueprint-Addon** (v1.0.1, by
NaysKutzu).

## 1.1.0

First Calagopus release.

### Pools

- Admin pool manager: create, edit, enable/disable, delete and duplicate pools
  (server, IPv4, optional alias, merged port ranges, allocation limit,
  enabled flag), with a server search picker and per-pool usage stats.
- IPv4 only; one pool per IP per node; unique per server+IP.
- Pools with a limit of `0` are unlimited.

### Server page

- **Dedicated IP** card on the existing Network page, between the network tabs
  and the allocations table (no panel components forked).
- Claim a port from an allowed range, `N of M assigned` counter, per-user
  permission gating. Renders nothing when the server has no pool.

### Quotas

- Dedicated usage no longer consumes the regular allocation quota:
  `servers.allocation_limit = base + Σ(enabled pool limits)`.
- Panel/API edits to the allocation limit are treated as the new base and the
  reservation is re-applied; budgets re-sync on startup.

### Cleanup

- Releasing a dedicated allocation deletes the `node_allocations` row, so the
  port cannot be handed to another server.
- Deleting a server removes all node allocations covered by its pools.
- Claiming is serialised per pool, so the limit cannot be raced past.

### Packaging

- Migrations ship with the archive and are embedded at build time.
- `PRODUCT_SPEC.md` documents the data model, API, permissions, quota model,
  cleanup guarantees, upgrade coupling and verification checklist.
