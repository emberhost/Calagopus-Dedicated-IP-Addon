import { Extension, ExtensionContext } from 'shared';
import AdminPoolsPage from './AdminPoolsPage.tsx';
import DedicatedPoolsPanel from './DedicatedPoolsPanel.tsx';

class DedicatedAllocationPoolExtension extends Extension {
  public cardConfigurationPage: React.FC | null = AdminPoolsPage;
  public cardComponent: React.FC | null = null;

  public initialize(ctx: ExtensionContext): void {
    // Mounted at the bottom of the existing server Network page. The component
    // renders nothing unless the server has a dedicated IP pool assigned, so
    // servers without one see the stock page unchanged.
    ctx.extensionRegistry.pages.server.network.container.appendContentComponent(DedicatedPoolsPanel);
  }
}

export default new DedicatedAllocationPoolExtension();
