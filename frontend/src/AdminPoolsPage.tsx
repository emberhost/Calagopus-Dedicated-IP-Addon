import { faNetworkWired, faPlus, faTrash } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import {
  ActionIcon,
  Badge,
  Group,
  Modal,
  NumberInput,
  Progress,
  Stack,
  Switch,
  Table,
  TextInput,
} from '@mantine/core';
import { useEffect, useRef, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import Button from '@/elements/buttons/Button.tsx';
import Spinner from '@/elements/Spinner.tsx';
import TitleCard from '@/elements/TitleCard.tsx';
import { useAdminCan } from '@/plugins/usePermissions.ts';
import { useToast } from '@/providers/ToastProvider.tsx';
import {
  AdminPool,
  PoolPayload,
  ServerOption,
  createPool,
  deletePool,
  formatPortRanges,
  getAdminPools,
  searchServers,
  setPoolEnabled,
  updatePool,
} from './api.ts';

const emptyRange = () => ({ start: 1024, end: 65535 });

function ServerPicker({
  value,
  onChange,
}: {
  value: ServerOption | null;
  onChange: (server: ServerOption | null) => void;
}) {
  const [search, setSearch] = useState(value ? `${value.name} (#${value.short_id ?? '?'})` : '');
  const [results, setResults] = useState<ServerOption[]>([]);
  const [open, setOpen] = useState(false);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (!open) {
      return;
    }

    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      searchServers(search)
        .then(setResults)
        .catch(() => setResults([]));
    }, 250);

    return () => window.clearTimeout(timer.current);
  }, [search, open]);

  return (
    <div className='relative'>
      <TextInput
        label='Server'
        placeholder='Search by name, owner or ID'
        value={search}
        onChange={(event) => {
          setSearch(event.currentTarget.value);
          onChange(null);
          setOpen(true);
        }}
        onFocus={() => setOpen(true)}
      />
      {open && results.length > 0 && (
        <div className='absolute z-30 mt-1 max-h-60 w-full overflow-y-auto rounded border border-(--mantine-color-default-border) bg-(--mantine-color-body) shadow-lg'>
          {results.map((server) => (
            <button
              key={server.uuid}
              type='button'
              className='block w-full px-3 py-2 text-left text-sm hover:bg-(--mantine-color-default-hover)'
              onClick={() => {
                onChange(server);
                setSearch(`${server.name} (#${server.short_id ?? '?'})`);
                setOpen(false);
              }}
            >
              {server.name} (#{server.short_id ?? '?'}) — {server.owner ?? 'unknown'} ·{' '}
              {server.node_name ?? 'unknown'}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function RangeEditor({
  ranges,
  onChange,
}: {
  ranges: PoolPayload['ranges'];
  onChange: (ranges: PoolPayload['ranges']) => void;
}) {
  return (
    <Stack gap='xs'>
      {ranges.map((range, index) => (
        <Group key={index} gap='xs' align='end'>
          <NumberInput
            label={index === 0 ? 'Start port' : undefined}
            min={1}
            max={65535}
            value={range.start}
            onChange={(value) =>
              onChange(
                ranges.map((entry, i) =>
                  i === index ? { ...entry, start: Number(value) || 0 } : entry,
                ),
              )
            }
          />
          <NumberInput
            label={index === 0 ? 'End port' : undefined}
            min={1}
            max={65535}
            value={range.end}
            onChange={(value) =>
              onChange(
                ranges.map((entry, i) =>
                  i === index ? { ...entry, end: Number(value) || 0 } : entry,
                ),
              )
            }
          />
          <ActionIcon
            variant='subtle'
            color='red'
            disabled={ranges.length <= 1}
            onClick={() => onChange(ranges.filter((_, i) => i !== index))}
          >
            <FontAwesomeIcon icon={faTrash} />
          </ActionIcon>
        </Group>
      ))}
      <div>
        <Button variant='default' size='xs' onClick={() => onChange([...ranges, emptyRange()])}>
          <FontAwesomeIcon icon={faPlus} /> Add range
        </Button>
      </div>
    </Stack>
  );
}

export default function DedicatedPoolsConfigurationPage() {
  const { addToast } = useToast();
  const canManage = useAdminCan('servers.allocations');

  const [pools, setPools] = useState<AdminPool[]>([]);
  const [summary, setSummary] = useState({ pools: 0, enabled: 0, assigned: 0 });
  const [loading, setLoading] = useState(true);

  const [server, setServer] = useState<ServerOption | null>(null);
  const [pickerKey, setPickerKey] = useState(0);
  const createRef = useRef<HTMLDivElement | null>(null);
  const [ip, setIp] = useState('');
  const [ipAlias, setIpAlias] = useState('');
  const [ranges, setRanges] = useState<PoolPayload['ranges']>([emptyRange()]);
  const [limit, setLimit] = useState(0);
  const [enabled, setEnabled] = useState(true);
  const [saving, setSaving] = useState(false);

  const [editing, setEditing] = useState<AdminPool | null>(null);
  const [editIp, setEditIp] = useState('');
  const [editAlias, setEditAlias] = useState('');
  const [editRanges, setEditRanges] = useState<PoolPayload['ranges']>([emptyRange()]);
  const [editLimit, setEditLimit] = useState(0);
  const [editEnabled, setEditEnabled] = useState(true);

  const reload = () => {
    setLoading(true);
    getAdminPools()
      .then((data) => {
        setPools(data.pools);
        setSummary(data.summary);
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'))
      .finally(() => setLoading(false));
  };

  useEffect(reload, []);

  const doCreate = () => {
    if (!server) {
      addToast('Select a server first.', 'error');
      return;
    }

    setSaving(true);
    createPool({ server_uuid: server.uuid, ip, ip_alias: ipAlias || null, ranges, allocation_limit: limit, enabled })
      .then(() => {
        addToast('Dedicated allocation pool created successfully.', 'success');
        setServer(null);
        setIp('');
        setIpAlias('');
        setRanges([emptyRange()]);
        setLimit(0);
        setEnabled(true);
        reload();
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'))
      .finally(() => setSaving(false));
  };

  const openEdit = (pool: AdminPool) => {
    setEditing(pool);
    setEditIp(pool.ip);
    setEditAlias(pool.ip_alias ?? '');
    setEditRanges(pool.port_ranges.length ? pool.port_ranges : [emptyRange()]);
    setEditLimit(pool.allocation_limit);
    setEditEnabled(pool.enabled);
  };

  const doUpdate = () => {
    if (!editing) {
      return;
    }

    setSaving(true);
    updatePool(editing.id, {
      ip: editIp,
      ip_alias: editAlias || null,
      ranges: editRanges,
      allocation_limit: editLimit,
      enabled: editEnabled,
    })
      .then(() => {
        addToast('Dedicated allocation pool updated successfully.', 'success');
        setEditing(null);
        reload();
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'))
      .finally(() => setSaving(false));
  };

  const doDuplicate = (pool: AdminPool) => {
    setServer({
      uuid: pool.server_uuid,
      name: pool.server_name,
      short_id: pool.server_short_id,
      owner: pool.owner,
      node_name: pool.node_name,
    });
    setPickerKey((key) => key + 1);
    setIp(pool.ip);
    setIpAlias(pool.ip_alias ?? '');
    setRanges(pool.port_ranges.map((range) => ({ ...range })));
    setLimit(pool.allocation_limit);
    setEnabled(pool.enabled);

    addToast('Pool settings copied to the create form — change the IP and save.', 'info');
    createRef.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  };

  const doToggle = (pool: AdminPool) => {
    setPoolEnabled(pool.id, !pool.enabled)
      .then(() => {
        addToast('Pool status updated successfully.', 'success');
        reload();
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'));
  };

  const doDelete = (pool: AdminPool) => {
    const message =
      pool.stats.assigned_to_server > 0
        ? `Remove the pool for ${pool.ip}? ${pool.stats.assigned_to_server} allocation(s) will remain on the server.`
        : `Remove the pool for ${pool.ip}?`;

    if (!window.confirm(message)) {
      return;
    }

    deletePool(pool.id)
      .then(() => {
        addToast('Pool removed successfully.', 'success');
        reload();
      })
      .catch((err) => addToast(httpErrorToHuman(err), 'error'));
  };

  return (
    <Stack gap='md'>
      <div className='grid gap-4 sm:grid-cols-3'>
        <TitleCard title='Configured pools' icon={<FontAwesomeIcon icon={faNetworkWired} />}>
          <span className='text-2xl font-semibold'>{summary.pools}</span>
        </TitleCard>
        <TitleCard title='Enabled pools' icon={<FontAwesomeIcon icon={faNetworkWired} />}>
          <span className='text-2xl font-semibold'>{summary.enabled}</span>
        </TitleCard>
        <TitleCard title='Dedicated allocations' icon={<FontAwesomeIcon icon={faNetworkWired} />}>
          <span className='text-2xl font-semibold'>{summary.assigned}</span>
        </TitleCard>
      </div>

      <div ref={createRef}>
      <TitleCard title='Create dedicated pool' icon={<FontAwesomeIcon icon={faPlus} />}>
        <Stack gap='md'>
          <div className='grid gap-4 md:grid-cols-2'>
            <ServerPicker key={pickerKey} value={server} onChange={setServer} />
            <TextInput
              label='Dedicated IP'
              placeholder='203.0.113.10'
              value={ip}
              onChange={(event) => setIp(event.currentTarget.value)}
            />
            <TextInput
              label='IP alias'
              placeholder='play.example.com'
              value={ipAlias}
              onChange={(event) => setIpAlias(event.currentTarget.value)}
            />
            <NumberInput
              label='Dedicated allocation limit'
              description='0 = unlimited'
              min={0}
              value={limit}
              onChange={(value) => setLimit(Number(value) || 0)}
            />
          </div>

          <RangeEditor ranges={ranges} onChange={setRanges} />

          <Group justify='space-between'>
            <Switch
              label='Enabled'
              checked={enabled}
              onChange={(event) => setEnabled(event.currentTarget.checked)}
            />
            <Button loading={saving} disabled={!canManage} onClick={doCreate}>
              Create pool
            </Button>
          </Group>
        </Stack>
      </TitleCard>
      </div>

      <TitleCard title='Configured pools' icon={<FontAwesomeIcon icon={faNetworkWired} />}>
        {loading ? (
          <Spinner.Centered />
        ) : pools.length === 0 ? (
          <p className='text-sm text-(--mantine-color-dimmed)'>No dedicated pools configured yet.</p>
        ) : (
          <Table.ScrollContainer minWidth={900}>
            <Table striped highlightOnHover>
              <Table.Thead>
                <Table.Tr>
                  <Table.Th>Server</Table.Th>
                  <Table.Th>IP</Table.Th>
                  <Table.Th>Port ranges</Table.Th>
                  <Table.Th>Limit</Table.Th>
                  <Table.Th>Usage</Table.Th>
                  <Table.Th>Status</Table.Th>
                  <Table.Th />
                </Table.Tr>
              </Table.Thead>
              <Table.Tbody>
                {pools.map((pool) => (
                  <Table.Tr key={pool.id}>
                    <Table.Td>
                      <div>{pool.server_name}</div>
                      <div className='text-xs text-(--mantine-color-dimmed)'>
                        #{pool.server_short_id ?? '?'} · {pool.owner ?? 'unknown'}
                      </div>
                    </Table.Td>
                    <Table.Td>
                      <code>{pool.ip}</code>
                      {pool.ip_alias && (
                        <div className='text-xs text-(--mantine-color-dimmed)'>{pool.ip_alias}</div>
                      )}
                    </Table.Td>
                    <Table.Td>{formatPortRanges(pool.port_ranges)}</Table.Td>
                    <Table.Td>
                      {pool.allocation_limit > 0 ? pool.allocation_limit : 'Unlimited'}
                    </Table.Td>
                    <Table.Td>
                      <div className='text-xs text-(--mantine-color-dimmed)'>
                        {pool.stats.assigned_to_server} on server, {pool.stats.available} free
                      </div>
                      <Progress value={Math.min(100, pool.stats.usage_percent)} size='xs' mt={4} />
                    </Table.Td>
                    <Table.Td>
                      <Badge color={pool.enabled ? 'green' : 'gray'}>
                        {pool.enabled ? 'Enabled' : 'Disabled'}
                      </Badge>
                    </Table.Td>
                    <Table.Td>
                      <Group gap='xs' justify='flex-end'>
                        <Button
                          size='xs'
                          variant='default'
                          disabled={!canManage}
                          onClick={() => doDuplicate(pool)}
                        >
                          Duplicate
                        </Button>
                        <Button
                          size='xs'
                          variant='default'
                          disabled={!canManage}
                          onClick={() => openEdit(pool)}
                        >
                          Edit
                        </Button>
                        <Button
                          size='xs'
                          variant='default'
                          disabled={!canManage}
                          onClick={() => doToggle(pool)}
                        >
                          {pool.enabled ? 'Disable' : 'Enable'}
                        </Button>
                        <Button
                          size='xs'
                          color='red'
                          variant='light'
                          disabled={!canManage}
                          onClick={() => doDelete(pool)}
                        >
                          Delete
                        </Button>
                      </Group>
                    </Table.Td>
                  </Table.Tr>
                ))}
              </Table.Tbody>
            </Table>
          </Table.ScrollContainer>
        )}
      </TitleCard>

      <Modal opened={editing !== null} onClose={() => setEditing(null)} title='Edit dedicated pool'>
        <Stack gap='md'>
          {editing && editing.stats.assigned_to_server > 0 && (
            <p className='text-sm text-(--mantine-color-dimmed)'>
              {editing.stats.assigned_to_server} allocation(s) are assigned on this IP. The IP and
              assigned ports cannot be changed.
            </p>
          )}
          <TextInput
            label='Dedicated IP'
            value={editIp}
            disabled={(editing?.stats.assigned_to_server ?? 0) > 0}
            onChange={(event) => setEditIp(event.currentTarget.value)}
          />
          <TextInput
            label='IP alias'
            value={editAlias}
            onChange={(event) => setEditAlias(event.currentTarget.value)}
          />
          <RangeEditor ranges={editRanges} onChange={setEditRanges} />
          <NumberInput
            label='Dedicated allocation limit'
            description='0 = unlimited'
            min={0}
            value={editLimit}
            onChange={(value) => setEditLimit(Number(value) || 0)}
          />
          <Switch
            label='Enabled'
            checked={editEnabled}
            onChange={(event) => setEditEnabled(event.currentTarget.checked)}
          />
          <Group justify='flex-end'>
            <Button variant='default' onClick={() => setEditing(null)}>
              Cancel
            </Button>
            <Button loading={saving} disabled={!canManage} onClick={doUpdate}>
              Save changes
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Stack>
  );
}
