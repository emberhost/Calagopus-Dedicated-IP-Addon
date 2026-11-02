import { Extension, ExtensionContext } from 'shared';
import AdminPoolsPage from './AdminPoolsPage.tsx';
import DedicatedIpsSection from './DedicatedIpsSection.tsx';

class DedicatedAllocationPoolExtension extends Extension {
  public cardConfigurationPage: React.FC | null = AdminPoolsPage;
  public cardComponent: React.FC | null = null;

  public initialize(ctx: ExtensionContext): void {
    // Mounted on the server Network page; the component portals into a
    // placeholder between the network tabs and the allocations table, and
    // renders nothing unless the server has a dedicated IP pool assigned.
    ctx.extensionRegistry.pages.server.network.container.appendContentComponent(DedicatedIpsSection);
  }
}

export default new DedicatedAllocationPoolExtension();
