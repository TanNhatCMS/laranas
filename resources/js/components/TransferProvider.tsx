import { createContext, useContext, useMemo, useSyncExternalStore, type ReactNode } from 'react';
import { transferQueue } from '../lib/browser/transfers';
import type { Transfer, UploadQueue } from '../lib/browser/uploadQueue';

interface TransferContextValue {
    queue: UploadQueue;
    transfers: readonly Transfer[];
}

const TransferContext = createContext<TransferContextValue | null>(null);

/** Subscribes the tree to the module-level queue; the queue itself outlives this component. */
export default function TransferProvider({ children, queue }: { children: ReactNode; queue?: UploadQueue }) {
    const active = queue ?? transferQueue();
    const transfers = useSyncExternalStore(
        (notify) => active.subscribe(notify),
        () => active.getTransfers(),
        () => active.getTransfers(),
    );
    const value = useMemo(() => ({ queue: active, transfers }), [active, transfers]);
    return <TransferContext.Provider value={value}>{children}</TransferContext.Provider>;
}

export function useTransfers(): TransferContextValue {
    const value = useContext(TransferContext);
    if (!value) throw new Error('useTransfers must be used inside TransferProvider');
    return value;
}
