// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import { apiPost } from '@/lib/api';
import DetailsPanel from '@/components/DetailsPanel';
import { makeFile, makeFolder } from './shellTestFixtures';

vi.mock('@/lib/api', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@/lib/api')>()),
    apiPost: vi.fn(),
}));

const user = { id: 1, name: 'Alice', username: 'alice' };
const comment = { id: 1, file_id: 5, user, body: 'hi @bob please look', created_at: 't1', mentions: [] };
const activity = { id: 9, action: 'uploaded', causer: user, created_at: 't2' };

function route(extra: Record<string, unknown> = {}) {
    vi.mocked(apiPost).mockImplementation((async (url: string) => {
        if (url in extra) return extra[url];
        if (url === '/api/v1/comments') return { success: true, data: { comments: [comment] } };
        if (url === '/api/v1/activity') return { success: true, data: { activities: [activity] } };
        return { success: true };
    }) as never);
}

beforeEach(() => vi.mocked(apiPost).mockReset());
afterEach(cleanup);

describe('DetailsPanel (Requirements 12.8, 12.9)', () => {
    it('lists comments with the @username highlighted, and the activity feed', async () => {
        route();
        const { container } = render(<DetailsPanel item={makeFile(5, 'a.txt')} onClose={() => undefined} />);
        await screen.findByText(/please look/);
        const mark = container.querySelector('mark[data-mention]');
        expect(mark?.getAttribute('data-mention')).toBe('bob');
        expect(mark?.textContent).toBe('@bob');
        await screen.findByText('uploaded');
        expect(vi.mocked(apiPost)).toHaveBeenCalledWith('/api/v1/activity', { subject_type: 'file', subject_id: 5 });
    });

    it('posts a comment, clears the input and reloads', async () => {
        route();
        render(<DetailsPanel item={makeFile(5, 'a.txt')} onClose={() => undefined} />);
        await screen.findByText(/please look/);
        const send = screen.getByRole('button', { name: 'Comment' });
        expect((send as HTMLButtonElement).disabled).toBe(true);
        const box = screen.getByLabelText('Add a comment') as HTMLTextAreaElement;
        fireEvent.change(box, { target: { value: '  hello  ' } });
        fireEvent.click(send);
        await waitFor(() =>
            expect(vi.mocked(apiPost)).toHaveBeenCalledWith('/api/v1/comments/create', { file_id: 5, body: 'hello' }),
        );
        await waitFor(() => expect(box.value).toBe(''));
    });

    it('shows the server message when posting fails', async () => {
        route({ '/api/v1/comments/create': { success: false, message: 'Not allowed' } });
        render(<DetailsPanel item={makeFile(5, 'a.txt')} onClose={() => undefined} />);
        await screen.findByText(/please look/);
        fireEvent.change(screen.getByLabelText('Add a comment'), { target: { value: 'x' } });
        fireEvent.click(screen.getByRole('button', { name: 'Comment' }));
        expect((await screen.findByRole('alert')).textContent).toBe('Not allowed');
    });

    it('shows only the activity feed for a folder', async () => {
        route();
        render(<DetailsPanel item={makeFolder(3, 'Docs')} onClose={() => undefined} />);
        await screen.findByText('uploaded');
        expect(screen.queryByLabelText('Add a comment')).toBeNull();
        expect(vi.mocked(apiPost)).toHaveBeenCalledWith('/api/v1/activity', { subject_type: 'folder', subject_id: 3 });
        expect(vi.mocked(apiPost)).not.toHaveBeenCalledWith('/api/v1/comments', expect.anything());
    });

    it('calls onClose', async () => {
        route();
        const onClose = vi.fn();
        render(<DetailsPanel item={makeFile(5, 'a.txt')} onClose={onClose} />);
        await screen.findByText('uploaded');
        fireEvent.click(screen.getByRole('button', { name: 'Close' }));
        expect(onClose).toHaveBeenCalledTimes(1);
    });
});
