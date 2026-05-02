export type ConnectionStatus =
  | 'disconnected'
  | 'connecting'
  | 'simulated-connected'
  | 'connected'
  | 'reconnecting'
  | 'failed';

export interface TransportEventPayload {
  readonly kind: string;
  readonly attempt?: number;
  readonly error?: string;
}
