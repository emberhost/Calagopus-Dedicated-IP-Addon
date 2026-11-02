import { Extension, ExtensionContext } from 'shared';
import AdminPoolsPage from './AdminPoolsPage.tsx';
import DedicatedIpsSection from './DedicatedIpsSection.tsx';

class DedicatedAllocationPoolExtension extends Extension {
  public cardConfigurationPage: React.FC | null = AdminPoolsPage;
  public cardComponent: React.FC | null = null;

  public initialize(ctx: ExtensionContext): void {
    // Placed above the regular allocations table on the server Network page.
    // The component renders nothing unless the server has a dedicated IP pool.
    ctx.extensionRegistry.pages.server.network.container.prependContentComponent(DedicatedIpsSection);
  }
}

export default new DedicatedAllocationPoolExtension();
