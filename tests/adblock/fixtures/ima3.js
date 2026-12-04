// « Vrai » SDK IMA du banc (sans protection) : une pub est toujours prête.
(function () {
  function Loader() { this.l = {}; }
  Loader.prototype.addEventListener = function (t, f) { (this.l[t] = this.l[t] || []).push(f); };
  Loader.prototype.requestAds = function () {
    var self = this;
    setTimeout(function () { (self.l.adsManagerLoaded || []).forEach(function (f) { f({}); }); }, 10);
  };
  window.google = { ima: {
    AdsLoader: Loader, AdDisplayContainer: function () { }, AdsRequest: function () { },
    AdsManagerLoadedEvent: { Type: { ADS_MANAGER_LOADED: 'adsManagerLoaded' } },
    AdErrorEvent: { Type: { AD_ERROR: 'adError' } },
  } };
})();
