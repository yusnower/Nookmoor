import { createHashHistory, createRootRoute, createRoute, createRouter, Navigate } from '@tanstack/react-router';
import { AppShell } from './components/layout/AppShell';
import { BotsIndexPage } from './pages/BotsIndexPage';
import { BotPage } from './pages/BotPage';
import { ChatLandingPage } from './pages/ChatLandingPage';
import { ChatConversationPage } from './pages/ChatConversationPage';
import { SettingsPage } from './pages/SettingsPage';
import { NotFoundPage } from './pages/NotFoundPage';

const rootRoute = createRootRoute({
  component: AppShell,
  notFoundComponent: NotFoundPage,
});

const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/',
  component: () => <Navigate to="/bots" replace />,
});

const botsIndexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/bots',
  component: BotsIndexPage,
});

const botRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/bots/$botId',
  component: BotPage,
});

const chatIndexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/chat',
  component: ChatLandingPage,
});

const chatRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/chat/$conversationId',
  component: ChatConversationPage,
});

const settingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/settings',
  component: SettingsPage,
});

const routeTree = rootRoute.addChildren([
  indexRoute,
  botsIndexRoute,
  botRoute,
  chatIndexRoute,
  chatRoute,
  settingsRoute,
]);

export const router = createRouter({
  routeTree,
  history: createHashHistory(),
  defaultPreload: false,
  scrollRestoration: false,
});

declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router;
  }
}
