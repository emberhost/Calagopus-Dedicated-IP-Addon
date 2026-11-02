import { faNetworkWired, faPlus, faTrash } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Badge, Group, NumberInput, Progress, Stack, Table } from '@mantine/core';
import { useCallback, useEffect, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import TitleCard from '@/elements/TitleCard.tsx';
import { useServerCan } from '@/plugins/usePermissions.ts';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import {
  ClientPool,
  ServerAllocation,
  createDedicatedAllocation,
  deleteDedicatedAllocation,
  formatPortRanges,
  getClientPools,
  getServerAllocations,
} from './api.ts';

function PoolCard({ pool, onChanged }: { pool: ClientPool; onChanged: () => void }) {
  const { addToast } = useToast();
  const server = useServerStore((state) => state.server);
  const canCreate = useServerCan('allocations.create');
  const [port, setPort] = useState<number | string>('');
  const [busy, setBusy] = useState(false);

  const assign = () => {
    const value = Number(port);

    if (!value || value < 1 || value > 65535) {
      addToast('Enter a valid port between 1 and 65535.', 'error');
      return;
    }

    setBusy(true);
    createDedicatedAllocation(server.uuid, pool.id, value)
      .then(() => {
        addToast('Dedicated allocation assigned.', 'success');
        setPort('');
        onChanged();
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'))
      .finally(() => setBusy(false));
  };

  return (
    <Stack gap='sm'>
      <Group justify='space-between' align='flex-start'>
        <div>
          <div className='flex items-center gap-2'>
            <code className='text-base'>{pool.ip}</code>
            {pool.ip_alias && <Badge variant='light'>{pool.ip_alias}</Badge>}
          </div>
          <div className='text-sm text-(--mantine-color-dimmed)'>
            Allowed ports: {formatPortRanges(pool.port_ranges)}
          </div>
        </div>
        <div className='text-right text-sm'>
          <div>
            {pool.stats.assigned_to_server} assigned · {pool.stats.available} free
          </div>
          <div className='text-(--mantine-color-dimmed)'>
            {pool.allocation_limit > 0
              ? `Limit ${pool.allocation_limit}`
              : `${pool.stats.total} ports in pool`}
          </div>
        </div>
      </Group>

      <Progress value={Math.min(100, pool.stats.usage_percent)} size='sm' />

      {canCreate && (
        <Group gap='xs' align='end'>
          <NumberInput
            label='Assign a port from this IP'
            placeholder='25565'
            min={1}
            max={65535}
            value={port}
            onChange={setPort}
          />
          <Button loading={busy} onClick={assign}>
            <FontAwesomeIcon icon={faPlus} /> Assign port
          </Button>
        </Group>
      )}
    </Stack>
  );
}

/**
 * Rendered on the server Network page. Shows nothing unless the server actually
 * has a dedicated IP pool assigned to it.
 */
export default function DedicatedPoolsPanel() {
  const { addToast } = useToast();
  const server = useServerStore((state) => state.server);
  const canRead = useServerCan('allocations.read');
  const canDelete = useServerCan('allocations.delete');

  const [pools, setPools] = useState<ClientPool[]>([]);
  const [primaryAllocation, setPrimaryAllocation] = useState<string | null>(null);
  const [allocations, setAllocations] = useState<ServerAllocation[]>([]);
  const [loaded, setLoaded] = useState(false);

  const reload = useCallback(() => {
    if (!canRead) {
      setLoaded(true);
      return;
    }

    Promise.all([getClientPools(server.uuid), getServerAllocations(server.uuid)])
      .then(([poolData, allocationData]) => {
        setPools(poolData.pools);
        setPrimaryAllocation(poolData.primary_allocation_uuid);
        setAllocations(allocationData);
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'))
      .finally(() => setLoaded(true));
  }, [server.uuid, canRead]);

  useEffect(reload, [reload]);

  if (!loaded || pools.length === 0) {
    return null;
  }

  const dedicatedIps = new Set(pools.map((pool) => pool.ip));
  const dedicatedAllocations = allocations.filter((allocation) => dedicatedIps.has(allocation.ip));

  const release = (allocation: ServerAllocation) => {
    if (!window.confirm(`Remove the allocation ${allocation.ip}:${allocation.port}?`)) {
      return;
    }

    deleteDedicatedAllocation(server.uuid, allocation.uuid)
      .then(() => {
        addToast('Allocation removed.', 'success');
        reload();
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'));
  };

  return (
    <Stack gap='md'>
      {pools.map((pool) => (
        <TitleCard
          key={pool.id}
          title={pool.ip_alias ?? pool.ip}
          icon={<FontAwesomeIcon icon={faNetworkWired} />}
        >
          <PoolCard pool={pool} onChanged={reload} />
        </TitleCard>
      ))}

      <TitleCard title='Dedicated allocations' icon={<FontAwesomeIcon icon={faNetworkWired} />}>
        {dedicatedAllocations.length === 0 ? (
          <p className='text-sm text-(--mantine-color-dimmed)'>
            No allocations have been created from these pools yet.
          </p>
        ) : (
          <Table>
            <Table.Thead>
              <Table.Tr>
                <Table.Th>IP</Table.Th>
                <Table.Th>Port</Table.Th>
                <Table.Th>Alias</Table.Th>
                <Table.Th />
              </Table.Tr>
            </Table.Thead>
            <Table.Tbody>
              {dedicatedAllocations.map((allocation) => (
                <Table.Tr key={allocation.uuid}>
                  <Table.Td>
                    <code>{allocation.ip}</code>
                  </Table.Td>
                  <Table.Td>{allocation.port}</Table.Td>
                  <Table.Td>{allocation.ip_alias ?? '—'}</Table.Td>
                  <Table.Td>
                    {allocation.uuid === primaryAllocation ? (
                      <Badge variant='light'>Primary</Badge>
                    ) : canDelete ? (
                      <Button size='xs' variant='light' color='red' onClick={() => release(allocation)}>
                        <FontAwesomeIcon icon={faTrash} /> Remove
                      </Button>
                    ) : null}
                  </Table.Td>
                </Table.Tr>
              ))}
            </Table.Tbody>
          </Table>
        )}
      </TitleCard>
    </Stack>
  );
}
