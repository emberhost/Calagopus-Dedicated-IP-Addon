import { faNetworkWired } from '@fortawesome/free-solid-svg-icons';
import { Extension, ExtensionContext } from 'shared';
import AdminPoolsPage from './AdminPoolsPage.tsx';
import DedicatedIpsPage from './DedicatedIpsPage.tsx';

class DedicatedAllocationPoolExtension extends Extension {
  public cardConfigurationPage: React.FC | null = AdminPoolsPage;
  public cardComponent: React.FC | null = null;

  public initialize(ctx: ExtensionContext): void {
    ctx.extensionRegistry.enterRoutes((routes) => {
      routes.addServerRoute({
        name: () => 'Dedicated IPs',
        path: '/dedicated-ips',
        element: DedicatedIpsPage,
        icon: faNetworkWired,
        permission: 'allocations.read',
      });
    });
  }
}

export default new DedicatedAllocationPoolExtension();
