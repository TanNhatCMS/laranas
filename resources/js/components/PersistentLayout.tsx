import type { ReactNode } from 'react';
import AntdProvider from './AntdProvider';
import TransferProvider from './TransferProvider';
import TransferWidget from './TransferWidget';

/**
 * Inertia default layout. React keeps this component mounted across page visits, so the
 * Transfer_Widget stays visible while the page content changes (Requirement 11.14).
 */
export default function PersistentLayout({ children }: { children?: ReactNode }) {
    return (
        <AntdProvider>
            <TransferProvider>
                {children}
                <TransferWidget />
            </TransferProvider>
        </AntdProvider>
    );
}
