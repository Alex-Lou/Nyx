/*
 * « Vidéo en incrustation » (⋮) — exécuté par Nyx dans le cadre principal
 * de l'onglet (ExecuteScript), seulement sur action explicite de
 * l'utilisateur. Rend un mot : exit, unsupported, none, asked, error.
 *
 * • vidéo choisie : celle qui joue, sinon la plus grande visible ;
 * • `disablePictureInPicture` posé par la page : levé pour CETTE vidéo,
 *   parce que l'utilisateur l'a demandé (jamais sinon) ;
 * • API standard `video.requestPictureInPicture()`. Si Chromium exige un
 *   geste dans la page (activation absente), un seul clic dans la page,
 *   dans les 10 s, lance l'incrustation.
 */
(function () {
  'use strict';
  try {
    if (document.pictureInPictureElement) {
      document.exitPictureInPicture().catch(function () { });
      return 'exit';
    }
    if (!document.pictureInPictureEnabled) return 'unsupported';
    var list = document.querySelectorAll('video');
    var best = null, score = -1;
    for (var i = 0; i < list.length && i < 200; i++) {
      var v = list[i];
      var r = v.getBoundingClientRect();
      var area = Math.max(0, r.width) * Math.max(0, r.height);
      if (v.readyState < 1 || area < 1) continue;
      var s = area + (!v.paused && !v.ended ? 1e9 : 0);
      if (s > score) { score = s; best = v; }
    }
    if (!best) return 'none';
    var video = best;
    if (video.disablePictureInPicture || video.hasAttribute('disablepictureinpicture')) {
      video.disablePictureInPicture = false;
      video.removeAttribute('disablepictureinpicture');
    }
    var arm = function () {
      if (window.__nyxPipArmed) return;
      window.__nyxPipArmed = true;
      var done = function () {
        window.removeEventListener('pointerup', once, true);
        window.__nyxPipArmed = false;
      };
      var once = function (e) {
        if (!e.isTrusted) return;
        done();
        video.requestPictureInPicture().catch(function () { });
      };
      window.addEventListener('pointerup', once, true);
      setTimeout(done, 10000);
    };
    video.requestPictureInPicture().catch(function (e) {
      if (e && e.name === 'NotAllowedError') arm();
    });
    return 'asked';
  } catch (e) {
    return 'error';
  }
})()
