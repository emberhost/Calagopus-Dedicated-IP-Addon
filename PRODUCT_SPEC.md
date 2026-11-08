# Dedicated Allocation Pool — Product Specification

A Calagopus Panel extension that gives individual game servers a pool of
**dedicated IP addresses** with their own port range, allocation limit and
independent quota, managed by administrators and consumed by server owners.

Ported from the Pterodactyl/Blueprint addon
[`Dedicated-IP-Blueprint-Addon`](https://github.com/NaysKutzu/Dedicated-IP-Blueprint-Addon)
(v1.0.1, identifier `dedicatedallocationpool`, author NaysKutzu), rebuilt as a
native Calagopus extension (Rust backend + React frontend).

| | |
|---|---|
| Package name | `dev.andyishereboi.dedicatedallocationpool` |
| Display name | Dedicated Allocation Pool |
| Type | Backend + frontend extension (`.c7s.zip`) |
| Minimum panel | `>=1.2.8` |
| Repository | `emberhost/Calagopus-Dedicated-IP-Addon` |

---

## 1. Problem & goals

A normal Calagopus server gets allocations from its node's shared IP. Some
customers need a **dedicated IP** (or several) with a specific port range, an
independent cap on how many ports they may claim, and the ability to pick their
own ports inside that range.

**Goals**

- Administrators define pools: `server + IPv4 + port ranges + optional limit + enabled`.
- Server owners see their pools and claim individual ports from the allowed
  ranges; claimed ports appear as normal panel allocations.
- Dedicated ports must never be handed to another server, and must be removed
  from the node when released.
- Dedicated usage must not consume the server's regular allocation quota.

**Non-goals**

- No IPv6 support (IPv4 only, enforced).
- No automatic IP provisioning or node-side network configuration.
- No per-port billing or invoicing.

---

## 2. Users & permissions

### Server owner (client side)

| Action | Permission |
|---|---|
| View the dedicated IP section and pools | `allocations.read` |
| Claim a port from a pool | `allocations.create` |
| Release an allocation (done from the panel's own allocations table) | `allocations.delete` |

The section is mounted on the existing **Network** page and renders **nothing**
when the server has no pool, so servers without a dedicated IP see the stock
page unchanged.

### Administrator

| Action | Permission |
|---|---|
| View pools, summary and server search | `servers.read` |
| Create / edit / enable / disable / delete pools, duplicate | `servers.allocations` |

Action buttons are **disabled (greyed out)** rather than hidden when the
administrator lacks `servers.allocations`.

---

## 3. Data model

### Owned tables

`dev_andyishereboi_dedicatedallocationpool_pools`

| Column | Type | Notes |
|---|---|---|
| `id` | BIGSERIAL | PK |
| `server_uuid` | UUID | FK `servers.uuid`, `ON DELETE CASCADE` |
| `ip` | INET | IPv4; unique per `(server_uuid, ip)` |
| `ip_alias` | VARCHAR(255) | optional display alias, copied into new node allocations |
| `port_ranges` | JSONB | `[{"start": 1024, "end": 65535}, …]`, normalised/merged |
| `port_start` / `port_end` | INTEGER | denormalised min/max, kept for compatibility |
| `allocation_limit` | INTEGER | `0` = unlimited |
| `enabled` | BOOLEAN | disabled pools are invisible to the client and reserve no budget |
| `created` / `updated` | TIMESTAMP | |

`dev_andyishereboi_dedicatedallocationpool_budgets`

| Column | Type | Notes |
|---|---|---|
| `server_uuid` | UUID | PK, FK `servers.uuid`, `ON DELETE CASCADE` |
| `base_limit` | INTEGER | the administrator's regular allocation quota |
| `reserved_limit` | INTEGER | sum of `enabled` pool limits with `allocation_limit > 0` |
| `updated` | TIMESTAMP | |

### Panel tables used

- `servers` — `uuid`, `node_uuid`, `allocation_uuid` (primary), `allocation_limit`
- `node_allocations` — `uuid`, `node_uuid`, `ip`, `ip_alias`, `port`
- `server_allocations` — `uuid`, `server_uuid`, `allocation_uuid`, `notes`, `created`
- `users`, `nodes` — for the admin pool list and server search

Nothing is added to panel tables; a port is "dedicated" **purely by matching**
a pool: `node_allocation.ip == pool.ip` and `port` inside one of
`pool.port_ranges`. Removing the extension leaves every allocation working as a
normal allocation.

---

## 4. Backend API

### Admin — `/api/admin/extensions/dev.andyishereboi.dedicatedallocationpool`

| Method & path | Permission | Purpose |
|---|---|---|
| `GET /` | `servers.read` | Pools with server/owner/node context, per-pool stats, summary (`pools`, `enabled`, `assigned`) |
| `GET /servers?search=&page=&per_page=` | `servers.read` | Server picker search (name, UUID, short id, owner username/email, node name) |
| `POST /` | `servers.allocations` | Create pool |
| `PUT /{pool}` | `servers.allocations` | Update pool |
| `PATCH /{pool}` | `servers.allocations` | Enable/disable |
| `DELETE /{pool}` | `servers.allocations` | Delete pool (allocations stay) |

Create/update body:

```json
{
  "server_uuid": "…", "ip": "203.0.113.10", "ip_alias": "play.example.com",
  "ranges": [{ "start": 1024, "end": 65535 }],
  "allocation_limit": 50, "enabled": true
}
```

Validation:

- `ip` must parse as **IPv4** (`Only IPv4 addresses are supported for dedicated pools.`)
- ranges: `1..=65535`, `start <= end`, at least one valid range, merged/sorted
- one pool per IP per **node**: an IP already pooled by any other server on the
  same node is rejected (`Another server on this node already has a dedicated pool for that IP.`)
- unique per `(server, ip)`
- update: cannot lower the limit below the ports already assigned, cannot change
  the IP while ports are assigned, cannot shrink ranges past assigned ports

### Client — `/api/client/servers/{server}/dedicated-ips`

| Method & path | Permission | Purpose |
|---|---|---|
| `GET /` | `allocations.read` | Enabled pools with stats + `primary_allocation_uuid` + the server's dedicated allocations |
| `POST /allocations` | `allocations.create` | Claim `{ "pool_id": 1, "port": 25565 }` |
| `DELETE /allocations/{allocation}` | `allocations.delete` | Release a dedicated allocation (also possible from the panel's own table) |

Claim semantics:

- port must be inside the pool ranges and `1..=65535`
- pool must be enabled and belong to the server
- limit enforced (`Cannot assign additional dedicated allocations: limit of N …`),
  under a per-pool cache lock so concurrent requests cannot bypass it
- reuses a free `node_allocation` on that IP/port when one exists, otherwise
  creates it (`NodeAllocation::create`), then links it (`ServerAllocation::create`)
- conflicts: `409` when the port belongs to another server or is already on this server
- logs `server:allocation.create` activity

Stats per pool: `total` (ports in ranges), `used` (node rows on the IP within ranges),
`available`, `assigned_to_server`, `usage_percent`.

---

## 5. Quota model (dedicated + regular allocations)

Dedicated ports must not consume the server's regular allocation quota.
Calagopus enforces `servers.allocation_limit` in its own route, which extensions
cannot intercept, so the addon manages that value:

```
servers.allocation_limit = budget.base_limit + sum(enabled pools' allocation_limit)
```

- Pool create / edit / enable / disable / delete → recalculate immediately.
- Pools with `allocation_limit = 0` (unlimited) reserve nothing, since unlimited
  cannot be represented in a numeric limit.
- Removing the last pool restores `base_limit`.
- **Panel/API edits**: a `Server` update handler treats any externally changed
  `allocation_limit` as the new **base** (regular quota), stores it in
  `budgets.base_limit` and re-applies the reservation. The addon's own writes use
  raw SQL and therefore do not re-trigger the handler (no feedback loop).
- A background `sync_all_budgets()` runs at startup and repairs drift after a
  crash, manual DB edit or upgrade.
- Values saturate at `i32::MAX`; practical ceiling is the number of ports.

---

## 6. Cleanup guarantees

Two model handlers are registered so the panel's own flows are covered, not just
the addon's API:

| Handler | Behaviour |
|---|---|
| `ServerAllocation` delete | If the deleted allocation is on a pool IP inside its ranges (and is not the server's primary), delete the `node_allocations` row too. Without this, the port would reappear as free and could be given to another server. |
| `Server` delete | Delete every `node_allocations` row covered by that server's pools (all rows on the pool IPs within the ranges), so no dedicated ports survive as free ports. Pools themselves cascade. |

The addon's own `DELETE /dedicated-ips/allocations/{uuid}` goes through
`ServerAllocation::delete()` so the same handler runs — one cleanup path.

**Deliberately not cleaned:** deleting a pool keeps its allocations on the server
(the original addon behaved the same, and removing bound ports would break a
running server). Those ports then stop matching a pool and behave as ordinary
allocations.

---

## 7. Frontend

### Admin — Extensions → Dedicated Allocation Pool (`cardConfigurationPage`)

- Summary cards: configured pools, enabled pools, dedicated allocations.
- Create form: server search picker, dedicated IP, IP alias, dynamic port ranges,
  dedicated allocation limit (`0 = unlimited`), enabled toggle.
- Pools table: server (+ short id, owner), IP (+ alias), ranges, limit, usage
  (`N assigned` counter + usage bar), enabled badge, actions.
- Actions: **Duplicate** (copies server/IP/alias/ranges/limit/enabled into the
  create form and scrolls to it), **Edit** (modal; IP locked while ports are
  assigned), **Enable/Disable**, **Delete** (confirms, warns that allocations stay).
- All mutating buttons are disabled without `servers.allocations`.

### Server — Network page section

- Placed **between the network tabs (Allocations / Firewall / Connections) and
  the allocations table**, without forking any panel component: the component
  portals into a placeholder inserted after `.mantine-Tabs-root`. If that anchor
  is missing the section simply does not render.
- Card title **Dedicated IP**, one row per pool: IP + alias badge, allowed ranges,
  `N of M assigned` counter (or `N assigned` when unlimited), and an
  "Assign a port from this IP" control.
- After a successful claim the panel's allocations query
  (`queryKeys.server(uuid).network.all()`) is invalidated, so the new port shows
  up immediately — the same behaviour as the panel's own Add button.
- Hidden entirely (renders `null`) when the server has no pool or the user lacks
  `allocations.read`.

Allocations themselves live **only** in the panel's own allocations table; the
addon no longer ships a second table and does not filter the panel's list.

---

## 8. Packaging, install & compatibility

- Installed as a `.c7s.zip` (source archive) on a panel with the `:heavy` image
  or a build toolchain; the panel compiles it at install time.
- Migrations are **embedded into the panel binary at build time**, so they must
  be present as a real `migrations/` directory when the panel is built. The
  panel's installer replaces that directory with a symlink to
  `database/extension-migrations/<id>`; exporting while that target is empty
  produces an archive without migrations and the routes will fail with
  `relation … does not exist`.
- Extension management (install/rebuild/restart/logs) requires the panel to
  report itself as the heavy container (`OCI_CONTAINER=official-heavy`).

### Coupling to panel internals (update checklist)

| Dependency | If it changes |
|---|---|
| `shared::models::{NodeAllocation, ServerAllocation, Server}` + `DeletableModel` / `UpdatableModel` handler APIs | Build fails (loudly) or cleanup stops firing |
| Panel table schema (`node_allocations`, `server_allocations`, `servers`, `users`, `nodes`) | Runtime 500s |
| Permission keys (`allocations.*`, `servers.read`, `servers.allocations`) | 403s |
| `.mantine-Tabs-root` DOM anchor | Section silently disappears (fails safe) |
| `queryKeys.server(uuid).network.all()` | Table does not auto-refresh after claiming |
| Internal element imports (`@/elements/...`, `@/plugins/...`, `@/stores/...`) | Build failure; the panel keeps running the previous binary |

---

## 9. Development workflow (dev panel)

`/root/dip-rebuild.sh` performs the whole loop:

1. restores a real `migrations/` directory from `database/extension-migrations/<id>`
2. exports the `.c7s.zip`
3. **verifies the archive byte-for-byte matches the working tree** (backend
   sources and presence of migrations) and aborts otherwise
4. copies it to `/app/extensions/` and verifies the copy
5. restarts the supervisor to build, waits for `succeeded`/`failed`
6. restarts the Vite dev server (its extension glob is resolved at startup)

Frontend-only changes need no rebuild: Vite hot-reloads them (restart Vite if the
extension set changed). Backend changes require a build (~1–2 minutes).

---

## 10. Verification checklist

1. Create a pool for a server (IPv4, ranges, limit 50, enabled).
2. Server → Network shows **Dedicated IP**; claim a port inside the range.
3. The allocation appears in the default allocations table; the counter increments.
4. Claiming a port outside the range / used by another server / over the limit is rejected.
5. Delete the allocation from the default table → row disappears from
   `node_allocations` too (check the node's allocation list).
6. Panel allocation limit for the server shows `base + 50`; removing the pool
   returns it to `base`.
7. Edit the server's allocation limit in the panel → the value becomes
   `typed base + reserved`.
8. Disable the pool → client section disappears, reservation drops to 0.
9. Delete the server → no pools, no node allocations on its pool IPs remain.
10. IPv6 or CIDR input is rejected with the IPv4-only message.

---

## 11. Known limitations / accepted trade-offs

- IPv4 only.
- No validation that the pool IP is actually routed to the node.
- Deleting a pool leaves its allocations (documented above).
- Pools limit ports, not IPs: one IP per pool; a server may have several pools on
  different IPs.
- Free node allocations that already exist on a pool IP (e.g. imported) are not
  reserved, so a *deployment* could still claim one; only ports the addon
  creates/assigns are guaranteed.
- Changing a pool's `ip_alias` does not rewrite it on existing allocations.
- The Network section relies on the panel's tab markup and on internal React
  Query keys; both degrade gracefully rather than crashing.
