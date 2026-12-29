<script lang="ts">
  let message = $state('');
  let dialogEl = $state<HTMLDialogElement>();

  export function show(msg: string) {
    message = msg;
    dialogEl?.showModal();
  }

  function close() {
    dialogEl?.close();
  }
</script>

<dialog
  class="app-alert-dialog"
  bind:this={dialogEl}
  onclick={(e) => e.target === dialogEl && close()}
>
  <div class="app-alert-dialog__body">
    <p class="app-alert-dialog__message">{message}</p>
    <button type="button" class="app-alert-dialog__btn" onclick={close}> OK </button>
  </div>
</dialog>

<style>
  .app-alert-dialog {
    border: 1px solid #e5e7eb;
    border-radius: 8px;
    padding: 0;
    max-width: 360px;
    width: 90%;
    box-shadow: 0 10px 25px rgba(0, 0, 0, 0.15);
    background: #ffffff;
    color: #111827;
  }

  .app-alert-dialog::backdrop {
    background: rgba(0, 0, 0, 0.4);
  }

  .app-alert-dialog__body {
    padding: 1.25rem;
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .app-alert-dialog__message {
    margin: 0;
    font-size: 0.925rem;
    line-height: 1.4;
  }

  .app-alert-dialog__btn {
    align-self: flex-end;
    padding: 0.4rem 1rem;
    border: none;
    border-radius: 6px;
    background: #dc2626;
    color: #ffffff;
    font-weight: 500;
    cursor: pointer;
  }

  .app-alert-dialog__btn:hover {
    background: #b91c1c;
  }
</style>
