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

export const getClientPools = async (
  uuid: string,
): Promise<{
  pools: ClientPool[];
  allocations: ServerAllocation[];
  primary_allocation_uuid: string | null;
}> => {
  const { data } = await axiosInstance.get(clientBase(uuid));
  return data;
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
