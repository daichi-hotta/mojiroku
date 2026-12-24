# 0006. Choose Vite and React over Next.js

- Status: Accepted
- Date: 2026-06-24

## Context

The author's other products use Next.js. Tauri serves static assets, so `output: 'export'`
would lose SSR, server components, server actions and API routes while retaining routing
and build overhead. Vite and React are common in Tauri apps, with fast hot module replacement,
clean static output and support for the same UI stack. Consistency has limited value for
the author's first Rust desktop app.

## Decision

Use **Vite, React and TypeScript** with shadcn/ui components, zustand state and Tailwind CSS.

## Consequences

Keep existing frontend skills and assets with a lightweight build, fast refresh and simple
Tauri packaging. This records the departure from Next.js. Choose a lightweight router such
as react-router in the next phase.
