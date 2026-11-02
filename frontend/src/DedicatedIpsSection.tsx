import { faNetworkWired, faPlus, faStar, faTrash } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Badge, Group, NumberInput, Stack, Table } from '@mantine/core';
import { useCallback, useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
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

const HOST_ID = 'ember-dedicated-ips-host';

/**
 * The extension API only offers slots above (prepended content) or below
 * (appended content) the whole page, but the dedicated table belongs between
 * the network tabs and the allocations table. So a placeholder is inserted
 * after the tabs at runtime and the section is rendered into it with a portal.
 * If the tabs are not found (panel markup changed), nothing is rendered.
 */
function useAnchorHost(id: string, anchorSelector: string): HTMLElement | null {
  const [host, setHost] = useState<HTMLElement | null>(null);

  useEffect(() => {
    let observer: MutationObserver | undefined;

    const attach = () => {
      const anchor = document.querySelector(anchorSelector);
      if (!anchor) {
        return false;
      }

      let element = document.getElementById(id);
      if (!element) {
        element = document.createElement('div');
        element.id = id;
        element.className = 'mb-4';
        anchor.after(element);
      }

      setHost(element);
      return true;
    };

    if (!attach()) {
      observer = new MutationObserver(() => {
        if (attach()) {
          observer?.disconnect();
        }
      });
      observer.observe(document.body, { childList: true, subtree: true });
    }

    return () => {
      observer?.disconnect();
      document.getElementById(id)?.remove();
      setHost(null);
    };
  }, [id, anchorSelector]);

  return host;
}

function relativeTime(value: string): string {
  const then = new Date(value).getTime();
  if (Number.isNaN(then)) {
    return '—';
  }

  const seconds = Math.max(0, Math.round((Date.now() - then) / 1000));
  if (seconds < 60) return `${seconds} second${seconds === 1 ? '' : 's'} ago`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} minute${minutes === 1 ? '' : 's'} ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} hour${hours === 1 ? '' : 's'} ago`;
  const days = Math.round(hours / 24);
  return `${days} day${days === 1 ? '' : 's'} ago`;
}

function PoolRow({ pool, onChanged }: { pool: ClientPool; onChanged: () => void }) {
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
            {pool.stats.assigned_to_server}
            {pool.allocation_limit > 0 ? ` of ${pool.allocation_limit}` : ''} assigned
          </div>
          <div className='text-(--mantine-color-dimmed)'>
            {pool.allocation_limit > 0 ? `Limit ${pool.allocation_limit}` : 'Unlimited'}
          </div>
        </div>
      </Group>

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

function Section() {
  const { addToast } = useToast();
  const server = useServerStore((state) => state.server);
  const canRead = useServerCan('allocations.read');
  const canDelete = useServerCan('allocations.delete');

  const [pools, setPools] = useState<ClientPool[]>([]);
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
        setAllocations(allocationData);
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'))
      .finally(() => setLoaded(true));
  }, [server.uuid, canRead]);

  useEffect(reload, [reload]);

  if (!loaded || pools.length === 0) {
    return null;
  }

  // An allocation counts as dedicated when it sits on a pool IP *and* inside that
  // pool's port ranges — matching the backend, which always checks both.
  const isDedicated = (allocation: ServerAllocation) =>
    pools.some(
      (pool) =>
        pool.ip === allocation.ip &&
        pool.port_ranges.some(
          (range) => allocation.port >= range.start && allocation.port <= range.end,
        ),
    );

  const dedicatedAllocations = allocations.filter(isDedicated);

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
    <>
      <TitleCard title='Dedicated IP' icon={<FontAwesomeIcon icon={faNetworkWired} />}>
      <Stack gap='md'>
        {pools.map((pool) => (
          <PoolRow key={pool.id} pool={pool} onChanged={reload} />
        ))}

        <div className='overflow-hidden rounded-md border border-(--mantine-color-default-border) bg-(--mantine-color-default)'>
          <Table verticalSpacing='sm'>
            <Table.Thead>
              <Table.Tr>
                <Table.Th className='w-10 py-2' />
                <Table.Th className='font-normal! text-nowrap'>Hostname</Table.Th>
                <Table.Th className='font-normal! text-nowrap'>Port</Table.Th>
                <Table.Th className='font-normal! text-nowrap'>Notes</Table.Th>
                <Table.Th className='font-normal! text-nowrap'>Created</Table.Th>
                <Table.Th className='w-10 py-2' />
              </Table.Tr>
            </Table.Thead>
            <Table.Tbody>
              {dedicatedAllocations.length === 0 ? (
                <Table.Tr>
                  <Table.Td colSpan={6} className='text-center text-(--mantine-color-dimmed)'>
                    No dedicated allocations assigned yet.
                  </Table.Td>
                </Table.Tr>
              ) : (
                dedicatedAllocations.map((allocation) => (
                  <Table.Tr key={allocation.uuid}>
                    <Table.Td className='w-10 text-center'>
                      {allocation.is_primary && (
                        <FontAwesomeIcon
                          icon={faStar}
                          className='text-(--mantine-color-yellow-text)'
                          aria-label='Primary'
                        />
                      )}
                    </Table.Td>
                    <Table.Td className='text-nowrap'>
                      <code>{allocation.ip}</code>
                    </Table.Td>
                    <Table.Td className='text-nowrap'>
                      <code>{allocation.port}</code>
                    </Table.Td>
                    <Table.Td className='text-nowrap'>{allocation.notes ?? ''}</Table.Td>
                    <Table.Td className='text-nowrap'>{relativeTime(allocation.created)}</Table.Td>
                    <Table.Td className='w-10 text-center'>
                      {!allocation.is_primary && canDelete && (
                        <Button
                          size='compact-xs'
                          variant='subtle'
                          color='red'
                          onClick={() => release(allocation)}
                        >
                          <FontAwesomeIcon icon={faTrash} />
                        </Button>
                      )}
                    </Table.Td>
                  </Table.Tr>
                ))
              )}
            </Table.Tbody>
          </Table>
        </div>
      </Stack>
      </TitleCard>

      <div className='mt-6 mb-2 text-base font-semibold text-(--mantine-color-dimmed)'>
        Default allocations
      </div>
    </>
  );
}

/**
 * Rendered on the server Network page between the tabs and the allocations
 * table. Nothing is shown unless the server has a dedicated IP pool assigned.
 */
export default function DedicatedIpsSection() {
  const host = useAnchorHost(HOST_ID, '.mantine-Tabs-root');

  if (!host) {
    return null;
  }

  return createPortal(<Section />, host);
}
