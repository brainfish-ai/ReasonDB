import { create } from 'zustand'
import { persist } from 'zustand/middleware'
import { deleteApiKey, storeApiKey } from '@/lib/keychain'

export interface Connection {
  id: string
  name: string
  host: string
  port: number
  basePath?: string
  apiKey?: string
  rememberApiKey?: boolean
  ssl: boolean
  color?: string
  group?: string
  createdAt: string
  lastUsedAt?: string
}

export interface ConnectionState {
  connections: Connection[]
  activeConnectionId: string | null
  isConnecting: boolean
  connectionError: string | null
  /** Connection waiting for an API key before it can open. */
  pendingAuthId: string | null

  // Actions
  addConnection: (connection: Omit<Connection, 'id' | 'createdAt'>) => Connection
  updateConnection: (id: string, updates: Partial<Connection>) => void
  deleteConnection: (id: string) => void
  setActiveConnection: (id: string | null) => void
  setConnecting: (isConnecting: boolean) => void
  setConnectionError: (error: string | null) => void
  setPendingAuth: (id: string | null) => void
  getConnection: (id: string) => Connection | undefined
  reset: () => void
}

const initialState = {
  connections: [],
  activeConnectionId: null,
  isConnecting: false,
  connectionError: null,
  pendingAuthId: null,
}

export const useConnectionStore = create<ConnectionState>()(
  persist(
    (set, get) => ({
      ...initialState,

      addConnection: (connection) => {
        const created: Connection = {
          ...connection,
          id: crypto.randomUUID(),
          createdAt: new Date().toISOString(),
        }
        if (created.apiKey) {
          storeApiKey(created.id, created.apiKey, {
            remember: Boolean(created.rememberApiKey),
          }).catch(() => {})
        }
        set((state) => ({
          connections: [...state.connections, created],
        }))
        return created
      },

      updateConnection: (id, updates) => {
        const existing = get().connections.find((conn) => conn.id === id)
        if (existing) {
          const nextKey = 'apiKey' in updates ? updates.apiKey : existing.apiKey
          const nextRemember =
            'rememberApiKey' in updates
              ? Boolean(updates.rememberApiKey)
              : Boolean(existing.rememberApiKey)
          if ('apiKey' in updates || 'rememberApiKey' in updates) {
            if (nextKey) {
              storeApiKey(id, nextKey, { remember: nextRemember }).catch(() => {})
            } else {
              deleteApiKey(id).catch(() => {})
            }
          }
        }
        set((state) => ({
          connections: state.connections.map((conn) =>
            conn.id === id ? { ...conn, ...updates } : conn
          ),
        }))
      },

      deleteConnection: (id) => {
        deleteApiKey(id).catch(() => {})
        set((state) => ({
          connections: state.connections.filter((conn) => conn.id !== id),
          activeConnectionId:
            state.activeConnectionId === id ? null : state.activeConnectionId,
        }))
      },

      setActiveConnection: (id) =>
        set((state) => {
          if (id) {
            return {
              activeConnectionId: id,
              connections: state.connections.map((conn) =>
                conn.id === id
                  ? { ...conn, lastUsedAt: new Date().toISOString() }
                  : conn
              ),
            }
          }
          return { activeConnectionId: id }
        }),

      setConnecting: (isConnecting) => set({ isConnecting }),

      setConnectionError: (connectionError) => set({ connectionError }),

      setPendingAuth: (pendingAuthId) => set({ pendingAuthId }),

      getConnection: (id) => get().connections.find((conn) => conn.id === id),

      reset: () => set(initialState),
    }),
    {
      name: 'reasondb-connections',
      partialize: (state) => ({
        connections: state.connections.map((conn) => ({
          ...conn,
          apiKey: undefined, // Never persist API keys inside the connection list blob
        })),
        activeConnectionId: state.activeConnectionId,
      }),
    }
  )
)
