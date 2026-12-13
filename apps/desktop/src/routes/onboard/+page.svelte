<script lang="ts">
  import { goto } from '$app/navigation';

  let currentStep = $state(1);

  let userName = $state('');
  let databaseKey = $state('');

  let copied = $state(false);
  let saved = $state(false);

  const generateCommand = 'openssl rand -hex 32';

  async function copyCommand() {
    try {
      await navigator.clipboard.writeText(generateCommand);
      copied = true;

      setTimeout(() => {
        copied = false;
      }, 2000);
    } catch (error) {
      console.error('Could not copy command:', error);
    }
  }

  function nextStep() {
    if (!userName.trim()) return;

    currentStep = 2;
  }

  function previousStep() {
    currentStep = 1;
  }

  function handleSubmit(event: SubmitEvent) {
    event.preventDefault();

    const trimmedName = userName.trim();
    const trimmedKey = databaseKey.trim();

    if (!trimmedName || !trimmedKey) return;

    localStorage.setItem('userName', trimmedName);
    localStorage.setItem('databaseKey', trimmedKey);

    saved = true;
    goto('/', { replaceState: true });
  }
</script>

<main class="setup-screen">
  <section class="setup-container">
    <header class="setup-header">
      <img src="/favicon.png" alt="" class="app-logo" />

      <div>
        <h1>Welcome</h1>
        <p>Let's get your application ready.</p>
      </div>
    </header>

    <div class="progress-section">
      <div class="progress-label">
        <span>Setup</span>
        <span>Step {currentStep} of 2</span>
      </div>

      <div class="progress-track">
        <div class="progress-fill" class:complete={currentStep === 2}></div>
      </div>
    </div>

    {#if currentStep === 1}
      <section class="step-content">
        <span class="step-label">STEP 01</span>

        <h2>What should we call you?</h2>

        <p class="description">Enter a username to personalize your application experience.</p>

        <form
          onsubmit={(event) => {
            event.preventDefault();
            nextStep();
          }}
        >
          <label for="username">Your username</label>

          <input
            id="username"
            bind:value={userName}
            type="text"
            placeholder="Enter your name"
            autocomplete="given-name"
            maxlength="80"
            required
          />

          <div class="form-actions">
            <button type="submit" class="primary-button" disabled={!userName.trim()}>
              Continue
              <span aria-hidden="true">→</span>
            </button>
          </div>
        </form>
      </section>
    {:else}
      <section class="step-content">
        <span class="step-label">STEP 02</span>

        <h2>Set up your database key</h2>

        <p class="description">
          Generate a secure random key using your terminal and paste it below.
        </p>

        <div class="instruction">
          <h3>Generate your key</h3>

          <p>Open your terminal and run the following command:</p>

          <div class="command-box">
            <code>{generateCommand}</code>

            <button type="button" class="copy-button" onclick={copyCommand}>
              {copied ? 'Copied' : 'Copy'}
            </button>
          </div>

          <p class="instruction-note">This generates a random 32-byte hexadecimal key.</p>
        </div>

        <form onsubmit={handleSubmit}>
          <label for="database-key">Database key</label>

          <input
            id="database-key"
            bind:value={databaseKey}
            type="password"
            placeholder="Paste your generated key"
            autocomplete="off"
            required
          />

          <div class="form-actions">
            <button type="button" class="secondary-button" onclick={previousStep}> Back </button>

            <button type="submit" class="primary-button" disabled={!databaseKey.trim()}>
              Save and continue
              <span aria-hidden="true">→</span>
            </button>
          </div>

          {#if saved}
            <p class="success-message" role="status">Setup completed successfully.</p>
          {/if}
        </form>
      </section>
    {/if}

    <footer class="setup-footer">
      <span>Application setup</span>
      <span>Configuration required</span>
    </footer>
  </section>
</main>

<style>
  :global(*) {
    box-sizing: border-box;
  }

  :global(body) {
    margin: 0;
    font-family: Arial, Helvetica, sans-serif;
    color: #292929;
    background: #f8f8f6;
    -webkit-font-smoothing: antialiased;
  }

  button,
  input {
    font: inherit;
  }

  .setup-screen {
    min-height: 100vh;
    width: 100%;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding: 75px 32px;
    background: #f8f8f6;
  }

  .setup-container {
    width: 100%;
    max-width: 620px;
    margin: 0 auto;
  }

  .setup-header {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-bottom: 48px;
  }

  .app-logo {
    width: 34px;
    height: 34px;
    object-fit: contain;
  }

  .setup-header h1 {
    margin: 0 0 5px;
    font-size: 19px;
    font-weight: 600;
  }

  .setup-header p {
    margin: 0;
    color: #858585;
    font-size: 13px;
  }

  .progress-section {
    margin-bottom: 55px;
  }

  .progress-label {
    display: flex;
    justify-content: space-between;
    margin-bottom: 12px;
    color: #777;
    font-size: 11px;
  }

  .progress-track {
    height: 3px;
    width: 100%;
    background: #e7e7e3;
  }

  .progress-fill {
    height: 100%;
    width: 50%;
    background: #555;
    transition: width 200ms ease;
  }

  .progress-fill.complete {
    width: 100%;
  }

  .step-label {
    display: block;
    margin-bottom: 15px;
    color: #999;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 1.5px;
  }

  .step-content h2 {
    margin: 0 0 10px;
    font-size: 25px;
    font-weight: 500;
    letter-spacing: -0.7px;
  }

  .description {
    margin: 0 0 35px;
    color: #858585;
    font-size: 13px;
    line-height: 1.7;
  }

  .step-content label {
    display: block;
    margin-bottom: 10px;
    color: #444;
    font-size: 12px;
    font-weight: 600;
  }

  .step-content input {
    display: block;
    width: 100%;
    height: 48px;
    padding: 0 15px;
    border: 1px solid #deded9;
    border-radius: 7px;
    outline: none;
    background: #fff;
    color: #333;
    font-size: 13px;
  }

  .step-content input::placeholder {
    color: #aaa;
  }

  .step-content input:focus {
    border-color: #858585;
  }

  .instruction {
    padding: 22px;
    margin-bottom: 30px;
    background: #f0f0ed;
    border-radius: 7px;
  }

  .instruction h3 {
    margin: 0 0 9px;
    font-size: 13px;
    font-weight: 600;
  }

  .instruction > p {
    margin: 0 0 15px;
    color: #777;
    font-size: 12px;
    line-height: 1.6;
  }

  .command-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 15px;
    padding: 13px 14px;
    background: #fff;
    border: 1px solid #e2e2de;
    border-radius: 5px;
  }

  .command-box code {
    overflow-x: auto;
    color: #444;
    font-size: 12px;
    white-space: nowrap;
  }

  .copy-button {
    flex-shrink: 0;
    padding: 5px 10px;
    border: 1px solid #deded9;
    border-radius: 4px;
    background: #fff;
    color: #444;
    font-size: 11px;
    cursor: pointer;
  }

  .copy-button:hover {
    background: #f5f5f2;
  }

  .instruction .instruction-note {
    margin: 13px 0 0;
    font-size: 11px;
  }

  .form-actions {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 12px;
    margin-top: 25px;
  }

  .primary-button,
  .secondary-button {
    min-height: 43px;
    padding: 0 19px;
    border-radius: 6px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .primary-button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 15px;
    border: 1px solid #333;
    background: #333;
    color: #fff;
  }

  .primary-button:hover:not(:disabled) {
    background: #555;
  }

  .primary-button:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .secondary-button {
    border: 1px solid #deded9;
    background: transparent;
    color: #555;
  }

  .secondary-button:hover {
    background: #eeeeea;
  }

  .success-message {
    margin-top: 20px;
    color: #397b51;
    font-size: 12px;
    text-align: right;
  }

  .setup-footer {
    display: flex;
    justify-content: space-between;
    gap: 15px;
    margin-top: 65px;
    padding-top: 18px;
    border-top: 1px solid #e7e7e3;
    color: #999;
    font-size: 11px;
  }

  @media (max-width: 600px) {
    .setup-screen {
      padding: 40px 22px;
    }

    .setup-header {
      margin-bottom: 40px;
    }

    .progress-section {
      margin-bottom: 42px;
    }

    .step-content h2 {
      font-size: 22px;
    }

    .instruction {
      padding: 16px;
    }

    .setup-footer {
      margin-top: 50px;
    }
  }
</style>
