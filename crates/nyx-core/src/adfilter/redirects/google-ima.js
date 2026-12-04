// Substitut NyxGuard du SDK Google IMA (ima3.js) — implémentation
// originale. Les lecteurs (JW Player, video.js-ima, Clappr…) trouvent l'API
// attendue ; chaque demande de pub échoue aussitôt (AD_ERROR « aucune
// pub »), le lecteur passe alors directement à la vidéo.
(function () {
  'use strict';
  if (window.google && window.google.ima && window.google.ima.__nyx) return;
  var noop = function () { };
  var later = function (f) { setTimeout(function () { try { f(); } catch (e) { } }, 0); };
  function Emitter() { this._l = {}; }
  Emitter.prototype.addEventListener = function (type, fn, capture, scope) {
    var types = Array.isArray(type) ? type : [type];
    for (var i = 0; i < types.length; i++) (this._l[types[i]] = this._l[types[i]] || []).push({ fn: fn, scope: scope });
  };
  Emitter.prototype.removeEventListener = function (type, fn) {
    var list = this._l[type] || [];
    for (var i = list.length - 1; i >= 0; i--) if (list[i].fn === fn) list.splice(i, 1);
  };
  Emitter.prototype._emit = function (type, ev) {
    var list = (this._l[type] || []).slice();
    for (var i = 0; i < list.length; i++) { try { list[i].fn.call(list[i].scope || null, ev); } catch (e) { } }
  };

  var AdError = function (msg, code) { this.message = msg || 'No ads'; this.code = code || 1009; };
  AdError.prototype.getErrorCode = function () { return this.code; };
  AdError.prototype.getVastErrorCode = function () { return 303; };
  AdError.prototype.getMessage = function () { return this.message; };
  AdError.prototype.getType = function () { return 'adLoadError'; };
  AdError.prototype.getInnerError = function () { return null; };
  AdError.prototype.toString = function () { return 'AdError ' + this.code + ': ' + this.message; };
  AdError.ErrorCode = { VAST_EMPTY_RESPONSE: 1009, UNKNOWN_ERROR: 900, VAST_NO_ADS_AFTER_WRAPPER: 303 };
  AdError.Type = { AD_LOAD: 'adLoadError', AD_PLAY: 'adPlayError' };

  var AdErrorEvent = function (err, ctx) { this.type = 'adError'; this._e = err; this._c = ctx; };
  AdErrorEvent.prototype.getError = function () { return this._e; };
  AdErrorEvent.prototype.getUserRequestContext = function () { return this._c || {}; };
  AdErrorEvent.Type = { AD_ERROR: 'adError' };

  var AdEvent = function (type) { this.type = type; };
  AdEvent.prototype.getAd = function () { return null; };
  AdEvent.prototype.getAdData = function () { return {}; };
  AdEvent.Type = {
    ALL_ADS_COMPLETED: 'allAdsCompleted', CLICK: 'click', COMPLETE: 'complete',
    CONTENT_PAUSE_REQUESTED: 'contentPauseRequested', CONTENT_RESUME_REQUESTED: 'contentResumeRequested',
    FIRST_QUARTILE: 'firstQuartile', IMPRESSION: 'impression', LOADED: 'loaded', MIDPOINT: 'midpoint',
    PAUSED: 'pause', RESUMED: 'resume', SKIPPED: 'skip', STARTED: 'start', THIRD_QUARTILE: 'thirdQuartile',
    USER_CLOSE: 'userClose', VOLUME_CHANGED: 'volumeChange', AD_BREAK_READY: 'adBreakReady',
    AD_METADATA: 'adMetadata', LOG: 'log', SKIPPABLE_STATE_CHANGED: 'skippableStateChanged',
    DURATION_CHANGE: 'durationChange', LINEAR_CHANGED: 'linearChanged', AD_PROGRESS: 'adProgress',
    AD_BUFFERING: 'adBuffering', INTERACTION: 'interaction', VIDEO_CLICKED: 'videoClicked',
  };

  function AdsManager() { Emitter.call(this); }
  AdsManager.prototype = Object.create(Emitter.prototype);
  ['init', 'start', 'stop', 'pause', 'resume', 'skip', 'resize', 'setVolume', 'destroy', 'collapse', 'expand',
    'focus', 'configureAdsManager', 'updateAdsRenderingSettings', 'discardAdBreak', 'clicked']
    .forEach(function (k) { AdsManager.prototype[k] = noop; });
  AdsManager.prototype.getCuePoints = function () { return []; };
  AdsManager.prototype.getRemainingTime = function () { return 0; };
  AdsManager.prototype.getVolume = function () { return 1; };
  AdsManager.prototype.getAdSkippableState = function () { return false; };
  AdsManager.prototype.isCustomClickTrackingUsed = function () { return false; };
  AdsManager.prototype.isCustomPlaybackUsed = function () { return false; };

  var AdsManagerLoadedEvent = function () { this.type = 'adsManagerLoaded'; };
  AdsManagerLoadedEvent.prototype.getAdsManager = function () { return new AdsManager(); };
  AdsManagerLoadedEvent.prototype.getUserRequestContext = function () { return {}; };
  AdsManagerLoadedEvent.Type = { ADS_MANAGER_LOADED: 'adsManagerLoaded' };

  function ImaSdkSettings() { this._p = {}; }
  ['setAutoPlayAdBreaks', 'setCookiesEnabled', 'setDisableCustomPlaybackForIOS10Plus', 'setLocale',
    'setNumRedirects', 'setPlayerType', 'setPlayerVersion', 'setPpid', 'setVpaidAllowed', 'setVpaidMode',
    'setSessionId', 'setFeatureFlags', 'setCompanionBackfill']
    .forEach(function (k) { ImaSdkSettings.prototype[k] = noop; });
  ['getCompanionBackfill', 'getDisableCustomPlaybackForIOS10Plus', 'getLocale', 'getNumRedirects',
    'getPlayerType', 'getPlayerVersion', 'getPpid', 'getVpaidMode', 'isCookiesEnabled', 'isVpaidAdapter',
    'getFeatureFlags']
    .forEach(function (k) { ImaSdkSettings.prototype[k] = function () { return undefined; }; });
  ImaSdkSettings.CompanionBackfillMode = { ALWAYS: 'always', ON_MASTER_AD: 'on_master_ad' };
  ImaSdkSettings.VpaidMode = { DISABLED: 0, ENABLED: 1, INSECURE: 2 };
  var settings = new ImaSdkSettings();

  function AdsLoader() { Emitter.call(this); }
  AdsLoader.prototype = Object.create(Emitter.prototype);
  AdsLoader.prototype.getSettings = function () { return settings; };
  AdsLoader.prototype.requestAds = function (req, ctx) {
    var self = this;
    later(function () { self._emit('adError', new AdErrorEvent(new AdError(), ctx)); });
  };
  AdsLoader.prototype.contentComplete = noop;
  AdsLoader.prototype.destroy = noop;
  AdsLoader.prototype.getVersion = function () { return '3.0.0'; };

  function AdDisplayContainer() { }
  AdDisplayContainer.prototype.initialize = noop;
  AdDisplayContainer.prototype.destroy = noop;

  function AdsRequest() { }
  AdsRequest.prototype.setAdWillAutoPlay = noop;
  AdsRequest.prototype.setAdWillPlayMuted = noop;
  AdsRequest.prototype.setContinuousPlayback = noop;

  function AdsRenderingSettings() { }

  function CompanionAdSelectionSettings() { }
  CompanionAdSelectionSettings.CreativeType = { ALL: 'All', FLASH: 'Flash', IMAGE: 'Image' };
  CompanionAdSelectionSettings.ResourceType = { ALL: 'All', HTML: 'Html', IFRAME: 'IFrame', STATIC: 'Static' };
  CompanionAdSelectionSettings.SizeCriteria = { IGNORE: 'IgnoreSize', SELECT_EXACT_MATCH: 'SelectExactMatch', SELECT_NEAR_MATCH: 'SelectNearMatch' };

  var ima = {
    __nyx: true,
    AdDisplayContainer: AdDisplayContainer, AdError: AdError, AdErrorEvent: AdErrorEvent, AdEvent: AdEvent,
    AdsLoader: AdsLoader, AdsManager: AdsManager, AdsManagerLoadedEvent: AdsManagerLoadedEvent,
    AdsRenderingSettings: AdsRenderingSettings, AdsRequest: AdsRequest,
    CompanionAdSelectionSettings: CompanionAdSelectionSettings, ImaSdkSettings: ImaSdkSettings,
    OmidAccessMode: { DOMAIN: 'domain', FULL: 'full', LIMITED: 'limited' },
    OmidVerificationVendor: {}, UiElements: { AD_ATTRIBUTION: 'adAttribution', COUNTDOWN: 'countdown' },
    UniversalAdIdInfo: function () { }, ViewMode: { FULLSCREEN: 'fullscreen', NORMAL: 'normal' },
    settings: settings, VERSION: '3.0.0',
  };
  window.google = window.google || {};
  window.google.ima = ima;
})();
