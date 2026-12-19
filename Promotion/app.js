// terminal-code 宣传页 · 轻量交互
(function () {
  'use strict';

  // 标记 JS 可用：CSS 仅在 html.js 下才做初始隐藏（禁用 JS 时内容仍可见）
  document.documentElement.className += ' js';

  // 顶部导航：滚动时加背景（让导航不透明可读）
  var nav = document.querySelector('.nav');
  function onScroll() {
    if (window.scrollY > 24) nav.classList.add('nav--solid');
    else nav.classList.remove('nav--solid');
  }
  window.addEventListener('scroll', onScroll);
  onScroll();

  // 打字机命令行：循环重打 hero 里那条命令
  var textEl = document.querySelector('.hero__cmd__text');
  var phrases = ['cargo run -- .', 'cargo run -- src/main.rs', 'cargo run', 'cargo build'];
  if (textEl) {
    var pi = 0, ci = 0, deleting = false;
    function type() {
      var phrase = phrases[pi];
      if (!deleting) {
        ci++;
        textEl.textContent = phrase.slice(0, ci);
        if (ci === phrase.length) { deleting = true; setTimeout(type, 1700); return; }
        setTimeout(type, 70);
      } else {
        ci--;
        textEl.textContent = phrase.slice(0, ci);
        if (ci === 0) { deleting = false; pi = (pi + 1) % phrases.length; }
        setTimeout(type, 26);
      }
    }
    type();
  }

  // 元素进入视口时淡入（卡片、区块）
  var revealEls = document.querySelectorAll('.card, .section__title, .split, .terminal');
  if ('IntersectionObserver' in window) {
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (e) {
        if (e.isIntersecting) { e.target.classList.add('revealed'); io.unobserve(e.target); }
      });
    }, { threshold: 0.12 });
    revealEls.forEach(function (el) { io.observe(el); });
  }
})();
