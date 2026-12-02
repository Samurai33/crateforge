import { QueryClient } from '@tanstack/react-query';

/** The app's single query client (shared so non-hook code can invalidate queries). */
export const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 30_000, retry: false, refetchOnWindowFocus: false } },
});
