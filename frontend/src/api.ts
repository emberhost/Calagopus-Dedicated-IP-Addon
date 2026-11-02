import { axiosInstance } from '@/api/axios.ts';

export const ADMIN_BASE = '/api/admin/extensions/dev.andyishereboi.dedicatedallocationpool';
export const clientBase = (uuid: string) =>
  `/api/client/servers/${uuid}/dedicated-ips`;

export interface PortRange {
  start: number;
  end: number;
}

export interface PoolStats {
  total: number;
  used: number;
  available: number;
  assigned_to_server: number;
  usage_percent: number;
}

export interface AdminPool {
  id: number;
  server_uuid: string;
  server_name: string;
  server_short_id: number | null;
  owner: string | null;
  node_name: string | null;
  ip: string;
  ip_alias: string | null;
  port_ranges: PortRange[];
  allocation_limit: number;
  enabled: boolean;
  stats: PoolStats;
}

export interface ServerOption {
  uuid: string;
  name: string;
  short_id: number | null;
  owner: string | null;
  node_name: string | null;
}

export interface ClientPool {
  id: number;
  ip: string;
  ip_alias: string | null;
  port_ranges: PortRange[];
  allocation_limit: number;
  enabled: boolean;
  stats: PoolStats;
}

export interface ServerAllocation {
  uuid: string;
  ip: string;
  ip_alias: string | null;
  port: number;
  notes: string | null;
  is_primary: boolean;
  created: string;
}

export const formatPortRange = (range: PortRange) =>
  range.start === range.end ? `${range.start}` : `${range.start}-${range.end}`;

export const formatPortRanges = (ranges: PortRange[]) => ranges.map(formatPortRange).join(', ');

export const getAdminPools = async (): Promise<{
  pools: AdminPool[];
  summary: { pools: number; enabled: number; assigned: number };
}> => {
  const { data } = await axiosInstance.get(`${ADMIN_BASE}`);
  return data;
};

export const searchServers = async (search: string): Promise<ServerOption[]> => {
  const { data } = await axiosInstance.get(`${ADMIN_BASE}/servers`, { params: { search } });
  return data.servers;
};

export interface PoolPayload {
  server_uuid?: string;
  ip: string;
  ip_alias: string | null;
  ranges: PortRange[];
  allocation_limit: number;
  enabled: boolean;
}

export const createPool = async (payload: PoolPayload) => {
  const { data } = await axiosInstance.post(`${ADMIN_BASE}`, payload);
  return data;
};

export const updatePool = async (id: number, payload: PoolPayload) => {
  await axiosInstance.put(`${ADMIN_BASE}/${id}`, payload);
};

export const setPoolEnabled = async (id: number, enabled: boolean) => {
  await axiosInstance.patch(`${ADMIN_BASE}/${id}`, { enabled });
};

export const deletePool = async (id: number) => {
  await axiosInstance.delete(`${ADMIN_BASE}/${id}`);
};

const poolCache = new Map<string, ClientPool[]>();
const poolRequests = new Map<string, Promise<ClientPool[]>>();

export const getClientPools = async (
  uuid: string,
): Promise<{
  pools: ClientPool[];
  allocations: ServerAllocation[];
  primary_allocation_uuid: string | null;
}> => {
  const { data } = await axiosInstance.get(clientBase(uuid));
  poolCache.set(uuid, data.pools);
  return data;
};

export const loadPools = (uuid: string): Promise<ClientPool[]> => {
  const cached = poolCache.get(uuid);
  if (cached) {
    return Promise.resolve(cached);
  }

  const pending = poolRequests.get(uuid);
  if (pending) {
    return pending;
  }

  const request = getClientPools(uuid)
    .then((data) => data.pools)
    .catch(() => [])
    .finally(() => poolRequests.delete(uuid));

  poolRequests.set(uuid, request);
  return request;
};

const allocationListUrl = /^\/api\/client\/servers\/([^/]+)\/allocations(\?|$)/;

const isDedicatedAllocation = (pools: ClientPool[], allocation: { ip: string; port: number }) =>
  pools.some(
    (pool) =>
      pool.ip === allocation.ip &&
      pool.port_ranges.some(
        (range) => allocation.port >= range.start && allocation.port <= range.end,
      ),
  );

export const serverUuidForAllocationList = (url: string | undefined): string | null => {
  const match = (url ?? '').match(allocationListUrl);
  return match ? match[1] : null;
};

/**
 * Removes dedicated allocations from the Panel's own allocations list so they
 * only appear in the dedicated IP table.
 */
export const hideDedicatedFromAllocationList = (response: {
  config?: { url?: string };
  data?: {
    allocations?: { data?: { ip: string; port: number }[]; total?: number };
  };
}): void => {
  const uuid = serverUuidForAllocationList(response?.config?.url);
  if (!uuid) {
    return;
  }

  const pools = poolCache.get(uuid);
  const listing = response?.data?.allocations;
  if (!pools?.length || !listing?.data) {
    return;
  }

  const before = listing.data.length;
  listing.data = listing.data.filter((allocation) => !isDedicatedAllocation(pools, allocation));

  const removed = before - listing.data.length;
  if (removed > 0 && typeof listing.total === 'number') {
    listing.total = Math.max(0, listing.total - removed);
  }
};

export const createDedicatedAllocation = async (uuid: string, poolId: number, port: number) => {
  const { data } = await axiosInstance.post(`${clientBase(uuid)}/allocations`, {
    pool_id: poolId,
    port,
  });
  return data;
};

export const deleteDedicatedAllocation = async (uuid: string, allocationUuid: string) => {
  await axiosInstance.delete(`${clientBase(uuid)}/allocations/${allocationUuid}`);
};

export const getServerAllocations = async (uuid: string): Promise<ServerAllocation[]> => {
  const { data } = await axiosInstance.get(`/api/client/servers/${uuid}/allocations`, {
    params: { page: 1, per_page: 100 },
  });
  return data.allocations.data;
};
