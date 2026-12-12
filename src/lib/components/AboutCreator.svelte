<script lang="ts">
  import { onMount } from 'svelte';
  import { Heart, ArrowUpRight } from 'lucide-svelte';
  import { desktop } from '../api';
  import { creatorLinks, supportEvent } from '../support';
  import CreatorLogo from './CreatorLogo.svelte';
  import { appVersion } from '../version';

  let activations = 0;
  let disabled = $state(false);
  let saving = false;
  let message = $state('');

  onMount(() => {
    if (desktop) {
      void supportEvent({ kind: 'status' })
        .then((value) => (disabled = value.disabled))
        .catch(() => {});
    }
  });

  async function activate() {
    if (disabled || saving || !desktop) return;
    activations++;
    if (activations < 33) return;
    saving = true;
    try {
      const result = await supportEvent({ kind: 'disable' });
      disabled = result.disabled;
      message = disabled ? 'Automatic support reminders are off.' : '';
    } catch {
      activations = 32;
      message = 'Could not save this preference. Try again.';
    } finally {
      saving = false;
    }
  }
</script>

<section class="about">
  <img src="/logo.png" alt="AlphaForge logo" />
  <div>
    <h3>AlphaForge <span>v{appVersion}</span></h3>
    <p>Lossless local AI anime background removal and metadata stripping powered by BEN3 &amp; ToonOut.</p>
    <small>
      Company:
      <button
        class="company-name"
        onclick={activate}
        onkeydown={(event) => {
          if (event.repeat) event.preventDefault();
        }}>Aitha</button
      >
    </small>
  </div>
</section>

{#if message}<p class="creator-message" role="status">{message}</p>{/if}

<section class="creator-support" aria-labelledby="creator-support-title">
  <div class="creator-heading">
    <CreatorLogo />
    <div>
      <h3 id="creator-support-title">Want to support the creator?</h3>
      <p>A little support helps Aitha keep AlphaForge growing.</p>
    </div>
  </div>
  <a class="primary creator-action" href={creatorLinks.kofi} target="_blank" rel="noreferrer">
    <Heart size={15} /> Support on Ko-fi <ArrowUpRight size={14} />
  </a>
  <a class="creator-github" href={creatorLinks.github} target="_blank" rel="noreferrer">
    Explore Aitha’s projects on GitHub <ArrowUpRight size={12} />
  </a>
</section>

<section class="settings-section">
  <h3>Open-Source Model & Runtime Credits</h3>
  <p>
    <strong>BEN3</strong> (DINOv3-B/16 matting, MIT / Meta DINOv3 License) by Prama LLC ·
    <a class="inline-link" href="https://huggingface.co/PramaLLC/BEN3" target="_blank" rel="noreferrer">HuggingFace</a>
  </p>
  <p>
    <strong>AlphaCut-maxxing</strong> (Selected-head BEN3 FP32 ONNX &amp; interactive UX inspiration) by Studio Yebisu ·
    <a class="inline-link" href="https://github.com/yebisu0529-ship-it/AlphaCut-maxxing" target="_blank" rel="noreferrer">GitHub</a>
  </p>
  <p>
    <strong>ONNX Runtime DirectML</strong> (MIT) by Microsoft ·
    <a class="inline-link" href="https://onnxruntime.ai" target="_blank" rel="noreferrer">Website</a>
  </p>
  <p>
    <strong>ToonOut</strong> (BiRefNet anime fine-tune, MIT) by Matteo Muratori &amp; Joël Seytre ·
    <a class="inline-link" href="https://github.com/MatteoKartoon/BiRefNet" target="_blank" rel="noreferrer">GitHub</a>
  </p>
  <p>
    <strong>vision.cpp &amp; GGUF Weights</strong> (MIT) by Acly ·
    <a class="inline-link" href="https://github.com/Acly/vision.cpp" target="_blank" rel="noreferrer">GitHub</a> ·
    <a class="inline-link" href="https://huggingface.co/Acly/BiRefNet-toonout-GGUF" target="_blank" rel="noreferrer">HuggingFace</a>
  </p>
  <p>
    <strong>Stage-2 Edge Reconstruction &amp; Defringing</strong> inspired by Forte &amp; Pitié (2021) Approximate Fast Foreground Colour Estimation &amp; He &amp; Sun Fast Guided Filter.
  </p>
</section>

<div class="fit-guide">
  <strong>Local by design</strong>
  <p>
    Images, neural inference, metadata stripping, settings, and history stay inside your portable AlphaForge folder. Downloads only fetch verified engine components; your images are never uploaded.
  </p>
  <p class="settings-credit">Made by Aitha and AI💕.</p>
</div>

<style>
  .company-name {
    display: inline;
    background: none;
    color: inherit;
    padding: 0;
    border: 0;
    border-radius: 2px;
    font: inherit;
    line-height: inherit;
    vertical-align: baseline;
  }
  .creator-message {
    font-size: 11px;
    color: var(--muted);
    line-height: 1.7;
    margin: 12px 0;
  }
  .creator-support {
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--deep);
    padding: 16px;
    margin: 20px 0 22px;
  }
  .creator-heading {
    display: flex;
    align-items: center;
    gap: 13px;
    margin-bottom: 15px;
  }
  .creator-heading h3 {
    font-size: 13px;
    font-weight: 600;
    line-height: 1.45;
  }
  .creator-heading p {
    font-size: 11px;
    color: var(--muted);
    line-height: 1.65;
    margin-top: 4px;
  }
  .creator-action {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    text-decoration: none;
    min-height: 39px;
  }
  .creator-github {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    font-size: 11px;
    color: var(--accent);
    text-decoration: none;
    margin-top: 13px;
  }
  .creator-github:hover,
  .inline-link:hover {
    text-decoration: underline;
  }
  .inline-link {
    color: var(--accent);
    text-decoration: none;
  }
</style>
