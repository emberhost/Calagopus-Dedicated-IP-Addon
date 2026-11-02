import { faNetworkWired, faPlus } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { Badge, Group, NumberInput, Stack } from '@mantine/core';
import { useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import TitleCard from '@/elements/TitleCard.tsx';
import { queryKeys } from '@/lib/queryKeys.ts';
import { useServerCan } from '@/plugins/usePermissions.ts';
import { useToast } from '@/providers/ToastProvider.tsx';
import { useServerStore } from '@/stores/server.ts';
import {
  ClientPool,
  createDedicatedAllocation,
  formatPortRanges,
  getClientPools,
} from './api.ts';

const HOST_ID = 'ember-dedicated-ips-host';

/**
 * The extension API only offers slots above (prepended content) or below
 * (appended content) the whole page, but the dedicated block belongs between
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

function PoolRow({ pool, onChanged }: { pool: ClientPool; onChanged: () => void }) {
  const { addToast } = useToast();
  const server = useServerStore((state) => state.server);
  const queryClient = useQueryClient();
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
        // The panel's allocations table is a separate query; refresh it the
        // same way its own "Add" button does.
        void queryClient.invalidateQueries({ queryKey: queryKeys.server(server.uuid).network.all() });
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

  const [pools, setPools] = useState<ClientPool[]>([]);

  const reload = useCallback(() => {
    if (!canRead) {
      return;
    }

    getClientPools(server.uuid)
      .then((data) => setPools(data.pools))
      .catch((err) => addToast(httpErrorToHuman(err), 'error'));
  }, [server.uuid, canRead]);

  useEffect(reload, [reload]);

  if (pools.length === 0) {
    return null;
  }

  return (
    <TitleCard title='Dedicated IP' icon={<FontAwesomeIcon icon={faNetworkWired} />}>
      <Stack gap='md'>
        {pools.map((pool) => (
          <PoolRow key={pool.id} pool={pool} onChanged={reload} />
        ))}
      </Stack>
    </TitleCard>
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
