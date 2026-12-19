import math
import random

from ursina import *
from ursina.lights import DirectionalLight
from ursina.prefabs.first_person_controller import FirstPersonController

app = Ursina()

# ---------- 全局游戏状态 ----------
TOTAL_COINS = 10
GAME_TIME = 60.0
score = 0
time_left = GAME_TIME
playing = True

# ---------- 1. 天空、地面、围墙和光照 ----------
Sky()
ground = Entity(model='plane', scale=(50, 1, 50), color=color.rgb(80, 140, 80),
                texture='white_cube', texture_scale=(50, 50), collider='box')

# 四面围墙，防止跑出地图
wall_color = color.rgb(130, 130, 140)
for pos, size in [((0, 1.5, -25), (50, 3, 1)), ((0, 1.5, 25), (50, 3, 1)),
                  ((-25, 1.5, 0), (1, 3, 50)), ((25, 1.5, 0), (1, 3, 50))]:
    Entity(model='cube', color=wall_color, position=pos, scale=size, collider='box')

DirectionalLight(y=20, z=-10, color=color.white)

# ---------- 2. 玩家（第一人称） ----------
player = FirstPersonController(y=2)
player.gravity = 1
player.jump_height = 1.5
NORMAL_SPEED, SPRINT_SPEED = 6, 10
player.speed = NORMAL_SPEED

# ---------- 3. 简易枪械（挂在相机上，带枪口火光） ----------
gun = Entity(parent=camera, model='cube', color=color.dark_gray,
             position=(0.55, -0.45, 1.1), scale=(0.12, 0.12, 0.6))
gun_rest = gun.position
muzzle = Entity(parent=gun, model='sphere', color=color.yellow, scale=0, position=(0, 0, 0.6))

# ---------- 4. 可射击的障碍方块（打碎后延迟重生） ----------
def spawn_block():
    return Entity(model='cube', color=color.random_color(),
                  position=(random.uniform(-22, 22), 0.5, random.uniform(-22, 22)),
                  collider='box')

blocks = [spawn_block() for _ in range(15)]

# ---------- 5. 金币（旋转漂浮 + 靠近自动收集） ----------
coins = []

class Coin(Entity):
    def __init__(self):
        super().__init__(model='sphere', color=color.gold, scale=0.6,
                         position=(random.uniform(-22, 22), 1, random.uniform(-22, 22)),
                         collider='box')
        self.base_y = self.y

    def update(self):
        if not playing:
            return
        self.rotation_y += 120 * time.dt
        self.y = self.base_y + math.sin(time.time() * 3 + self.x) * 0.2
        if Vec3(self.x - player.x, 0, self.z - player.z).length() < 1.0:
            collect_coin(self)

# ---------- 6. HUD：得分、倒计时、提示、中央消息 ----------
score_text = Text('', position=(-0.45, 0.45), origin=(-0.5, 0), scale=1.4, background=True)
timer_text = Text('', position=(0.45, 0.45), origin=(0.5, 0), scale=1.4, background=True)
message = Text('', origin=(0, 0), scale=3, color=color.yellow, background=True)
Text("WASD 移动 | 空格 跳跃 | Shift 疾跑 | 左键 射击 | ESC 释放鼠标 | R 重开 | Q 退出",
     scale=1, background=True)

crosshair = Entity(parent=camera.ui, model='quad', color=color.white, scale=0.003, position=(0, 0))

# ---------- 7. 粒子特效 ----------
def burst(pos, c):
    for i in range(6):
        p = Entity(model='cube', color=c, position=pos, scale=0.12)
        target = pos + Vec3(random.uniform(-1.5, 1.5), random.uniform(0.5, 2), random.uniform(-1.5, 1.5))
        p.animate_position(target, duration=0.4, curve=curve.out_expo)
        p.animate_scale(0.01, duration=0.4)
        destroy(p, delay=0.45)

# ---------- 8. 游戏逻辑 ----------
def update_hud():
    score_text.text = f'得分: {score}'

def collect_coin(coin):
    global score
    if not playing:
        return
    score += 10
    update_hud()
    burst(coin.world_position, color.gold)
    coins.remove(coin)
    destroy(coin)
    if not coins:
        game_over(True)

def shoot():
    if not playing:
        return
    # 枪口火光 + 后坐力
    muzzle.scale = 0.25
    muzzle.animate_scale(0, duration=0.1)
    gun.position = gun_rest + Vec3(0, -0.05, -0.15)
    invoke(setattr, gun, 'position', gun_rest, delay=0.08)

    hit = raycast(camera.world_position, camera.forward, distance=60, ignore=(player, gun, muzzle))
    if not hit.hit:
        return
    burst(hit.world_point, hit.entity.color)
    if hit.entity in blocks:
        score += 5
        update_hud()
        blocks.remove(hit.entity)
        destroy(hit.entity)
        invoke(lambda: blocks.append(spawn_block()), delay=3)

def game_over(win):
    global playing
    playing = False
    mouse.locked = False
    player.speed = 0
    message.text = '你赢了！按 R 重新开始' if win else '时间到！按 R 重新开始'
    message.color = color.lime if win else color.orange

def reset_game():
    global score, time_left, playing
    for e in blocks + coins:
        destroy(e)
    blocks.clear()
    coins.clear()
    blocks.extend(spawn_block() for _ in range(15))
    coins.extend(Coin() for _ in range(TOTAL_COINS))
    score, time_left, playing = 0, GAME_TIME, True
    player.speed = NORMAL_SPEED
    player.position = Vec3(0, 2, 0)
    mouse.locked = True
    message.text = ''
    update_hud()

def update():
    global time_left
    if playing:
        time_left -= time.dt
        timer_text.text = f'时间: {max(time_left, 0):.1f}s'
        if time_left <= 0:
            game_over(False)

def input(key):
    if key == 'left mouse down':
        shoot()
    elif key == 'shift down':
        player.speed = SPRINT_SPEED
    elif key == 'shift up':
        player.speed = NORMAL_SPEED
    elif key == 'escape':
        mouse.locked = not mouse.locked
    elif key == 'r':
        reset_game()
    elif key == 'q':
        application.quit()

# ---------- 初始化 ----------
coins.extend(Coin() for _ in range(TOTAL_COINS))
update_hud()
timer_text.text = f'时间: {GAME_TIME:.1f}s'

app.run()
