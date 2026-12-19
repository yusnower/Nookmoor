import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { RouterProvider } from '@tanstack/react-router';
import { MantineProvider } from '@mantine/core';
import { Notifications } from '@mantine/notifications';
import { router } from './router';
import { theme } from './theme';
import { appearanceManager } from './lib/appearance';

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      retry: 1,
      refetchOnWindowFocus: false,
    },
  },
});

export default function App() {
  return (
    <MantineProvider theme={theme} defaultColorScheme="auto" colorSchemeManager={appearanceManager}>
      <QueryClientProvider client={queryClient}>
        <Notifications position="bottom-right" limit={3} autoClose={3800} />
        <RouterProvider router={router} />
      </QueryClientProvider>
    </MantineProvider>
  );
}
