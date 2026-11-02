import { Extension, ExtensionContext } from 'shared';
import AdminPoolsPage from './AdminPoolsPage.tsx';
import DedicatedIpsSection from './DedicatedIpsSection.tsx';
import { hideDedicatedFromAllocationList, loadPools, serverUuidForAllocationList } from './api.ts';

class DedicatedAllocationPoolExtension extends Extension {
  public cardConfigurationPage: React.FC | null = AdminPoolsPage;
  public cardComponent: React.FC | null = null;

  public initialize(ctx: ExtensionContext): void {
    // Mounted on the server Network page; the component portals into a
    // placeholder between the network tabs and the allocations table, and
    // renders nothing unless the server has a dedicated IP pool assigned.
    ctx.extensionRegistry.pages.server.network.container.appendContentComponent(DedicatedIpsSection);

    ctx.extensionRegistry.enterEvents((events) => {
      // Keep a cache of the server's pools so the list below can be filtered,
      // and warm it as soon as the panel asks for allocations.
      events.api.addRequestHandler((event) => {
        const uuid = serverUuidForAllocationList(event.data.url);
        if (uuid) {
          void loadPools(uuid);
        }
      });

      // Dedicated allocations belong to the dedicated IP table only.
      events.api.addResponseHandler((event) => hideDedicatedFromAllocationList(event.data));
    });
  }
}

export default new DedicatedAllocationPoolExtension();
