<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { emit, listen } from '@tauri-apps/api/event';
  import { type UnlistenFn } from '@tauri-apps/api/event';

  import { onMount, tick } from 'svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { stat } from '@tauri-apps/plugin-fs';
  import NewChat from '#lib/components/NewChat.svelte';
  import ContinueChat from '#lib/components/ContinueChat.svelte';
  import type { Message, Conversation, DraftAttachment, Attachment } from '#lib/utils/types.ts';
  import { Store } from '@tauri-apps/plugin-store';
  import { message } from '@tauri-apps/plugin-dialog';

  let attachments = $state<DraftAttachment[]>([]);

  let isSelecting = $state(false);
  import { resolve, sep } from '@tauri-apps/api/path';
  import AlertDialog from '#lib/components/AlertDialog.svelte';

  async function isInside(filePath: string, workingDirectory: string): Promise<boolean> {
    const [base, target] = await Promise.all([resolve(workingDirectory), resolve(filePath)]);

    // Ensure base ends with the OS separator ('/' or '\') so '/work' doesn't match '/work-other'
    const basePrefix = base.endsWith(sep()) ? base : `${base}${sep()}`;
    return target.startsWith(basePrefix);
  }

  async function addAttachments() {
    if (isSelecting) return;
    const now = Math.floor(Date.now() / 1000);

    try {
      isSelecting = true;

      const selected = await open({
        multiple: true,
        directory: false,
        title: 'Select attachments',
        defaultPath: (workingDirectory as string) || undefined,
      });

      if (!selected) return;

      const paths = Array.isArray(selected) ? selected : [selected];
      const validPaths: string[] = [];
      const rejectedCount = { count: 0 };

      for (const filePath of paths) {
        if (workingDirectory && !(await isInside(filePath, workingDirectory as string))) {
          rejectedCount.count++;
          continue;
        }
        validPaths.push(filePath);
      }

      // ... inside your handler after counting rejected files:
      if (rejectedCount.count > 0) {
        alertDialog?.show(
          `${rejectedCount.count} file(s) were skipped because they are outside the working directory.`
        );
      }

      const newAttachments: Attachment[] = await Promise.all(
        validPaths
          .filter((path) => !attachments.some((item) => item.path === path))
          .map(async (path) => {
            const metadata = await stat(path);

            return {
              id: crypto.randomUUID(),
              messageId: 0,
              name: path.split(/[\\/]/).pop() || 'Unknown file',
              path,
              createdAt: now,
              size: metadata.size,
              mimeType: null,
            };
          })
      );

      attachments = [...attachments, ...newAttachments];
    } catch (error) {
      console.error('Failed to select attachments:', error);
      consoleLogTerminal(`Message ${error}`);
    } finally {
      isSelecting = false;
    }
  }

  async function consoleLogTerminal(message: String) {
    await invoke('log_to_terminal', {
      message,
    });
  }

  function removeAttachment(id: string) {
    attachments = attachments.filter((attachment) => attachment.id !== id);
  }

  // --------------------------------------------------
  // STATE
  // --------------------------------------------------

  let messages = $state<Message[]>([]);

  let conversationId = $state<string | null>(null);
  let modelName = $state<string | null>(null);

  let bottomElement = $state<HTMLDivElement>();
  let viewportElement = $state<HTMLElement | null>(null);

  let input = $state('');
  let isLoading = $state(false);

  let inputElement = $state<HTMLTextAreaElement>();
  let activeAgentMsgId = $state<string | null>(null);
  let workingDirectory: String = $state('');
  let alertDialog = $state<ReturnType<typeof AlertDialog>>();

  // --------------------------------------------------
  // SCROLLING
  // --------------------------------------------------

  async function scrollToBottom() {
    await tick();

    requestAnimationFrame(() => {
      bottomElement?.scrollIntoView({
        behavior: 'smooth',
        block: 'end',
      });
    });
  }

  // --------------------------------------------------
  // INPUT FOCUS
  // --------------------------------------------------

  function focusInput() {
    inputElement?.focus();
  }

  // --------------------------------------------------
  // NEW CHAT
  // --------------------------------------------------

  function newChat() {
    if (isLoading) return;

    conversationId = null;

    messages = [];

    activeAgentMsgId = null;
    input = '';

    focusInput();
  }
  async function handleResumeAgent() {}

  // --------------------------------------------------
  // GLOBAL KEYBOARD SHORTCUTS
  // --------------------------------------------------

  function handleGlobalKeydown(event: KeyboardEvent) {
    const modifier = event.metaKey || event.ctrlKey;
    const target = event.target;

    const typing =
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      (target instanceof HTMLElement && target.isContentEditable);

    if (modifier && event.key.toLowerCase() === 'n') {
      event.preventDefault();
      newChat();
      return;
    }

    if (event.key === 'Escape' && !typing) {
      focusInput();
    }

    if (event.key === '/' && !modifier && !event.altKey && !typing) {
      event.preventDefault();
      focusInput();
    }
  }

  // --------------------------------------------------
  // GLOBAL STREAMING EVENT LISTENER
  // --------------------------------------------------

  async function loadMessages(targetId = conversationId) {
    try {
      // Pass targetId explicitly to avoid state race conditions during quick clicks
      messages = await invoke<Message[]>('get_chat_messages', {
        conversationId: targetId,
      });
      consoleLogTerminal(JSON.stringify(messages));

      await scrollToBottom();
    } catch (err) {
      console.error('Failed to load conversation:', err);
    }
  }
  let newStatus = $state('Waiting...');
  onMount(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    // Read model preference.
    modelName = localStorage.getItem('modelName');
    let unlistenStatus: UnlistenFn;
    async function setupListeners() {
      // 1. Listen for the simple string event
      unlistenStatus = await listen<string>('status-update', async (event) => {
        newStatus = event.payload;
        if (newStatus === 'Done') {
          await loadMessages();
        }
      });
    }

    setupListeners();

    async function getWorkingDir() {
      const store = await Store.load('settings.json');
      const savedWorkingDir = await store.get<{ value: string }>('WORKING_DIR');
      if (savedWorkingDir) workingDirectory = savedWorkingDir.value;
    }
    getWorkingDir();

    // Listen for Gemini streaming tokens.
    listen<string>('agent-token', (event) => {
      if (disposed || !activeAgentMsgId) return;

      const messageId = activeAgentMsgId;

      messages = messages.map((message) =>
        message.id === messageId
          ? {
              ...message,
              content: message.content + event.payload,
            }
          : message
      );

      void scrollToBottom();
    })
      .then((unsubscribe) => {
        if (disposed) {
          unsubscribe();
        } else {
          unlisten = unsubscribe;
        }
      })
      .catch((error) => {
        console.error('Failed to register agent listener:', error);
      });
    // Register keyboard shortcuts.
    window.addEventListener('keydown', handleGlobalKeydown);

    focusInput();

    // Cleanup.
    return () => {
      disposed = true;

      unlisten?.();

      window.removeEventListener('keydown', handleGlobalKeydown);
    };
  });

  // --------------------------------------------------
  // CREATE CONVERSATION WHEN NEEDED
  // --------------------------------------------------

  async function ensureConversation(): Promise<string> {
    if (conversationId) {
      return conversationId;
    }

    const chat = await invoke<Conversation>('create_chat');

    conversationId = chat.id;

    return chat.id;
  }

  // --------------------------------------------------
  // SEND MESSAGE
  // --------------------------------------------------

  async function handleSendMessage(event: SubmitEvent) {
    event.preventDefault();

    const prompt = input.trim();

    if ((!prompt && attachments.length === 0) || isLoading) return;

    isLoading = true;
    input = '';

    // Snapshot attachments for this message.
    const messageAttachments = [...attachments];

    const userMessageId = crypto.randomUUID();
    const agentMessageId = crypto.randomUUID();
    // Clear selected attachments.
    attachments = [];

    void scrollToBottom();

    try {
      const chatId = await ensureConversation();
      const now = Math.floor(Date.now() / 1000);

      const userMessage: Message = {
        id: userMessageId,
        conversationId: chatId,
        role: 'user',
        content: prompt,
        createdAt: now,
        attachments: messageAttachments.map((attachment) => ({
          ...attachment,
          messageId: 0,
          createdAt: now,
        })),
      };

      const agentMessage: Message = {
        id: agentMessageId,
        conversationId: chatId,
        role: 'assistant',
        content: '',
        createdAt: now,
        attachments: [],
      };

      messages = [...messages, userMessage, agentMessage];

      activeAgentMsgId = agentMessageId;

      await invoke('ask_agent', {
        prompt,
        conversationId: chatId,
        attachments: messageAttachments,
        runId: null,
      });

      await emit('chat-created', {});
    } catch (error) {
      const errorString = String(error);

      const errorMessage = errorString.includes('SETUP_REQUIRED')
        ? '⚠️ Workspace Configuration Required: Please navigate to Settings and specify your Google AI Studio API Key.'
        : `Runtime Execution Failure: ${errorString}`;

      messages = messages.map((message) =>
        message.id === agentMessageId ? { ...message, text: errorMessage } : message
      );

      // Restore attachments if sending fails.
      attachments = [...messageAttachments, ...attachments];
    } finally {
      activeAgentMsgId = null;
      isLoading = false;

      void scrollToBottom();
      focusInput();
    }
  }
</script>

<div class="chat-page">
  <AlertDialog bind:this={alertDialog} />
  {#if messages.length === 0}
    <NewChat
      {handleSendMessage}
      bind:inputElement
      bind:input
      bind:modelName
      {isLoading}
      {isSelecting}
      {addAttachments}
      {removeAttachment}
      {attachments}
    />
  {:else}
    <ContinueChat
      {handleSendMessage}
      bind:inputElement
      bind:input
      bind:modelName
      {isLoading}
      {isSelecting}
      {addAttachments}
      {activeAgentMsgId}
      {removeAttachment}
      {attachments}
      {messages}
      {viewportElement}
      bind:bottomElement
      {handleResumeAgent}
    />
  {/if}
</div>

<style>
  .chat-page {
    display: flex;
    flex: 1;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    color: #383731;
    background: #faf9f6;
  }
</style>
