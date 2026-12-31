#!/usr/bin/env python3
# A small picture of the item under the pointer. It is made when it is asked for, beside the window: the tree is drawn and answers while it is
# made. It is kept until the drawing changes: coming back to the item, a pan, a zoom, another view opened make no new one; a new wall does.
# The picture shows the thing: its pixels are looked at in a picture of the window.
# A stub fails: an icon or an empty frame for a picture, one made for every row, one made anew each time, one that never changes again.
# needs: p36-tree, p36-seen, p36-pictures
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'p36ui.inc')).read())

HOUSE = pb_house()
AWAY = dict(scroll=[1000, 52], lines=0)
WAIT = 60


def at(rect):
    """The pointer over the middle of it: a wheel that does not turn."""
    return dict(scroll=eb_mid(rect), lines=0)


def come(r, start, item, what):
    """The state goes asked -> making -> ready; the tree has its rows all the while. The picture when it is ready."""
    seen = []
    for i in range(start, start + WAIT):
        t = pb_tree(r, i, what)
        pic = t['picture']
        if not any(x['rect'] for x in t['rows']):
            fail(what + ': the tree waits for the picture')
        if pic:
            if pic['item'] != item:
                fail(f"{what}: the picture is of {pic['item']}")
            seen.append(pic['state'])
            if pic['state'] == 'ready':
                if not is_rect(pic['rect']) or not pic['digest'] or eb_meet(pic['rect'], t['rect']):
                    fail(f"{what}: the picture lies beside the tree, not on it: {pic['rect']}, the tree {t['rect']}")
                return pic
    fail(f'{what}: no picture after {WAIT} looks: {seen[-3:]}')


say = pb_script('pictures', render=True)
r = say(HOUSE + [INSPECT])
pb_ready(r, HOUSE + [INSPECT], len(HOUSE) + 1, 'the house')
r = say([PB_OPEN, AWAY, INSPECT])
t = pb_tree(r, 2)
if t['picture']:
    fail('no picture without a pointer on an item')
r = say([at(pb_row(t, 'plan:Beds')['rect'])] + [INSPECT] * WAIT + [dict(shot='plan.png', keepPointer=True)])
plan = come(r, 1, 'plan:Beds', 'a plan view')
if plan['made'] != 1:
    fail(f"one item was pointed at, {plan['made']} pictures were made")
img = png(os.path.join(say.out, 'plan.png'))
x, y, w, h = plan['rect']
px = region_px(img, [x + 4, y + 4, w - 8, h - 8], 1)
base = max(set(p[2] for p in px), key=[p[2] for p in px].count)
ink = sum(1 for p in px if differs(p[2], base, 40)) / max(1, len(px))
if w < 120 or h < 80 or not 0.01 < ink < 0.7:
    fail(f'the picture shows the plan: {w:.0f} x {h:.0f} points, {ink:.3f} of it is not background')

# Kept: away and back, a pan, another view open, a selection. Another item has its own.
r = say([AWAY, INSPECT, R('zoom', mode='in'), R('planview.open', name='Tiles'), R('select', handles=['a0000000']), CLEAR, at(pb_row(t, 'plan:Beds')['rect'])] + [INSPECT] * WAIT)
if pb_tree(r, 1)['picture']:
    fail('the picture goes with the pointer')
again = come(r, 7, 'plan:Beds', 'back on the plan view')
if again['digest'] != plan['digest'] or again['made'] != 1:
    fail(f"it is kept: made {again['made']}, the same picture {again['digest'] == plan['digest']}")
r = say([at(pb_row(t, 'view:v0')['rect'])] + [INSPECT] * WAIT)
front = come(r, 1, 'view:v0', 'an elevation')
if front['made'] != 2 or front['digest'] == plan['digest']:
    fail('an elevation has a picture of its own')
r = say([at(pb_row(t, 'sheet:A1')['rect'])] + [INSPECT] * WAIT)
if come(r, 1, 'sheet:A1', 'a sheet')['made'] != 3:
    fail('a sheet has a picture of its own')

# The drawing changes: a new wall is in the next picture, and nothing is made before it is asked for.
r = say([AWAY, R('wall', points=[[6, 2], [6, 8]], thickness=0.12, exterior=False), INSPECT, at(pb_row(t, 'plan:Beds')['rect'])] + [INSPECT] * WAIT)
new = come(r, 4, 'plan:Beds', 'the plan view after a new wall')
if new['digest'] == plan['digest'] or new['made'] != 4:
    fail(f"the picture follows the drawing: made {new['made']}, changed {new['digest'] != plan['digest']}")

# What has no picture says why, and the tree goes on.
r = say([R('home.new'), INSPECT])
t = pb_tree(r, 1)
r = say([at(pb_row(t, 'layout:Layout1')['rect'])] + [INSPECT] * WAIT)
pic = pb_tree(r, WAIT)['picture']
if not pic or pic['state'] != 'none' or not pic['why']:
    fail('an empty layout has no picture, and it is said: ' + str(pic))
print('PASS 05')
