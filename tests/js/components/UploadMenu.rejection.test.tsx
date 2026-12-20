// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import { apiPost } from '@/lib/api';
import { createUploadQueue } from '@/lib/browser/uploadQueue';
import UploadMenu from '@/components/UploadMenu';
import { useUploadFlow } from '@/components/useUploadFlow';
import { flush, gatedTransport } from './uploadTestTransport';

vi.mock('@/lib/api', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@/lib/api')>()),
    apiPost: vi.fn(),
}));

afterEach(() => {
    cleanup();
    vi.mocked(apiPost).mockReset();
});

function Harness({
    queue,
    maxSingleBytes,
    allowedTypes,
}: {
    queue: ReturnType<typeof createUploadQueue>;
    maxSingleBytes?: number;
    allowedTypes?: string[];
}) {
    const flow = useUploadFlow({
        folderId: 1,
        folderName: 'Docs',
        existingNames: [],
        queue,
        maxSingleBytes,
        allowedTypes,
    });
    return (
        <>
            <UploadMenu onFiles={(c) => void flow.start(c)} />
            {flow.dialogs}
        </>
    );
}

const sized = (name: string, size: number, type = 'text/plain') => new File([new Uint8Array(size)], name, { type });

async function pick(files: File[]) {
    await act(async () => {
        fireEvent.change(screen.getByTestId('upload-files-input'), { target: { files } });
        await flush();
    });
}

function setup(props: { maxSingleBytes?: number; allowedTypes?: string[] } = {}) {
    const queue = createUploadQueue({ transport: gatedTransport().transport, beforeUnloadTarget: null });
    render(<Harness queue={queue} {...props} />);
    return queue;
}

describe('UploadMenu rejection (Requirements 8.9, 11.11)', () => {
    it('shows one alert naming each rejected file and reason, and still enqueues the valid files', async () => {
        vi.mocked(apiPost).mockResolvedValue({ success: true, data: { used_bytes: 0, quota_bytes: 1000 } } as never);
        const queue = setup({ maxSingleBytes: 100, allowedTypes: ['text/plain'] });
        await pick([
            sized('ok.txt', 10),
            sized('huge.txt', 500),
            sized('pic.png', 10, 'image/png'),
            sized('fine.txt', 20),
        ]);

        const alerts = screen.getAllByRole('alert');
        expect(alerts).toHaveLength(1);
        const alert = within(alerts[0]);
        expect(alert.getByText(/huge\.txt: file is larger than the maximum upload size/)).toBeTruthy();
        expect(alert.getByText(/pic\.png: file type is not allowed/)).toBeTruthy();
        expect(alert.getByText('2 files were not uploaded:')).toBeTruthy();
        expect(queue.getTransfers().map((t) => t.request.fileName)).toEqual(['ok.txt', 'fine.txt']);
    });

    it('rejects files that exceed the remaining quota, in order, and keeps those that fit', async () => {
        vi.mocked(apiPost).mockResolvedValue({ success: true, data: { used_bytes: 900, quota_bytes: 1000 } } as never);
        const queue = setup();
        await pick([sized('a.txt', 60), sized('b.txt', 60), sized('c.txt', 40)]);
        expect(screen.getByRole('alert').textContent).toContain('b.txt: not enough storage quota left');
        expect(queue.getTransfers().map((t) => t.request.fileName)).toEqual(['a.txt', 'c.txt']);
    });

    it('shows no alert when every file is accepted, and dismisses when closed', async () => {
        vi.mocked(apiPost).mockResolvedValue({ success: true, data: { used_bytes: 0, quota_bytes: 1000 } } as never);
        const queue = setup({ maxSingleBytes: 100 });
        await pick([sized('ok.txt', 10)]);
        expect(screen.queryByRole('alert')).toBeNull();
        expect(queue.getTransfers()).toHaveLength(1);

        await pick([sized('big.txt', 500)]);
        expect(screen.getByRole('alert')).toBeTruthy();
        fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
        expect(screen.queryByRole('alert')).toBeNull();
    });

    it('sends the relative path for each file of a picked folder', async () => {
        vi.mocked(apiPost).mockResolvedValue({ success: true, data: { used_bytes: 0, quota_bytes: 1000 } } as never);
        const queue = setup();
        const nested = sized('a.txt', 5);
        Object.defineProperty(nested, 'webkitRelativePath', { value: 'photos/2024/a.txt' });
        await act(async () => {
            fireEvent.change(screen.getByTestId('upload-folder-input'), { target: { files: [nested] } });
            await flush();
        });
        expect(queue.getTransfers()[0].request.relativePath).toBe('photos/2024/a.txt');
    });
});
